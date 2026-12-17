//! ai-image-model: which installed model Open WebUI uses to make (generate) and to change (edit) images. Registry: Docker/ComfyUI/models.json.

use serde_json::{Map, Value, json};
use std::path::Path;

pub const TASKS: [&str; 2] = ["generate", "edit"];

#[derive(Debug, PartialEq)]
pub enum Cmd {
    List,
    Show,
    Set { task: String, name: String },
    Test { task: String },
    Refresh,
    Help,
}

pub fn parse(args: &[String]) -> Result<Cmd, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] | ["-h"] | ["--help"] | ["help"] => Ok(Cmd::Help),
        ["list"] => Ok(Cmd::List),
        ["show"] => Ok(Cmd::Show),
        ["refresh"] => Ok(Cmd::Refresh),
        ["set", task, name] if TASKS.contains(task) => Ok(Cmd::Set { task: task.to_string(), name: name.to_string() }),
        ["set", task, ..] if !TASKS.contains(task) => Err(format!("unknown task '{task}': use generate or edit")),
        ["set", ..] => Err("usage: ai-image-model set generate|edit <name>".into()),
        ["test", task] if TASKS.contains(task) => Ok(Cmd::Test { task: task.to_string() }),
        ["test", ..] => Err("usage: ai-image-model test generate|edit".into()),
        [other, ..] => Err(format!("unknown command '{other}'")),
    }
}

pub const HELP: &str = "ai-image-model: which local model makes and changes images in Open WebUI

Usage (ai-server, sudo):
  ai-image-model list                      installed models: task, license, measured speed, active
  ai-image-model show                      the models in use now
  ai-image-model set generate <name>       use <name> to make new images (test image, rollback on failure)
  ai-image-model set edit <name>           use <name> to change uploaded photos (same)
  ai-image-model test generate|edit        make one test image with the current setting
  ai-image-model refresh                   load edited guides (Docker/ComfyUI/prompting/) and model choices (models.json) for the chat AI
  ai-image-model -h | --help

Models and their files: ~/HomeLab-AI-Server/Docker/ComfyUI/models.json (README ComfyUI, \"Switch the image model\").";

/// Models of the registry that can do `task`, in file order.
pub fn names_for<'a>(reg: &'a Map<String, Value>, task: &str) -> Vec<&'a str> {
    reg.iter().filter(|(_, m)| m.get(task).is_some()).map(|(n, _)| n.as_str()).collect()
}

/// The registry model whose diffusion file the stored workflow loads (Open WebUI keeps only the workflow, no name).
pub fn model_of<'a>(reg: &'a Map<String, Value>, task: &str, unet: Option<&str>) -> Option<&'a str> {
    let want = format!("diffusion_models/{}", unet?);
    reg.iter()
        .filter(|(_, m)| m.get(task).is_some())
        .find(|(_, m)| m.get("files").and_then(Value::as_array).is_some_and(|f| f.iter().any(|x| x.as_str() == Some(&want))))
        .map(|(n, _)| n.as_str())
}

/// Files of a model that are missing under `models_dir`.
pub fn missing_files(model: &Value, models_dir: &Path) -> Vec<String> {
    model.get("files").and_then(Value::as_array).map(|fs| fs.iter().filter_map(Value::as_str).filter(|f| !models_dir.join(f).is_file()).map(str::to_string).collect()).unwrap_or_default()
}

/// The `apply` payload for image_setup.py: the task's workflow and prompting guide (read by `read`) and node mapping.
pub fn apply_payload(reg: &Map<String, Value>, task: &str, name: &str, read: impl Fn(&str) -> Result<String, String>) -> Result<Value, String> {
    let m = reg.get(name).ok_or_else(|| format!("unknown model '{name}'"))?;
    let t = m.get(task).ok_or_else(|| format!("{name} cannot {task}; for {task}: {}", names_for(reg, task).join(", ")))?;
    let path = t.get("workflow").and_then(Value::as_str).ok_or("registry: workflow missing")?;
    let wf: Value = serde_json::from_str(&read(path)?).map_err(|e| format!("{path}: {e}"))?;
    let nodes = t.get("nodes").cloned().unwrap_or(json!([]));
    for n in nodes.as_array().into_iter().flatten() {
        for id in n.get("node_ids").and_then(Value::as_array).into_iter().flatten() {
            let id = id.as_str().unwrap_or("");
            if wf.get(id).is_none() {
                return Err(format!("{path}: node '{id}' from models.json is not in the workflow"));
            }
        }
    }
    let guide = match t.get("guide").and_then(Value::as_str) {
        Some(p) => read(p)?,
        None => String::new(),
    };
    Ok(json!({ task: {"name": name, "workflow": wf, "nodes": nodes, "guide": guide} }))
}

/// Every model for which `usable` holds, with each task it can do: workflow, node mapping, guide, when to choose it (`choose`), measured speed. The chat AI picks from these per image.
pub fn catalogue(reg: &Map<String, Value>, usable: impl Fn(&Value) -> bool, read: impl Fn(&str) -> Result<String, String>) -> Result<Value, String> {
    let mut out = Map::new();
    for (name, m) in reg.iter().filter(|(_, m)| usable(m)) {
        let mut entry = Map::new();
        entry.insert("label".into(), m.get("label").cloned().unwrap_or(Value::Null));
        for task in TASKS.iter().filter(|t| m.get(**t).is_some()) {
            let mut t = apply_payload(reg, task, name, &read)?[*task].as_object().cloned().unwrap_or_default();
            t.remove("name");
            t.insert("choose".into(), m.pointer(&format!("/{task}/choose")).cloned().unwrap_or(Value::String(String::new())));
            t.insert("measured".into(), m.pointer(&format!("/measured/{task}")).cloned().unwrap_or(Value::String(String::new())));
            entry.insert(task.to_string(), Value::Object(t));
        }
        out.insert(name.clone(), Value::Object(entry));
    }
    Ok(Value::Object(out))
}

/// One line per (model, task): the table `list` prints.
pub fn rows(reg: &Map<String, Value>, current: &Value, models_dir: &Path) -> Vec<String> {
    let mut out = vec![format!("{:<9} {:<22} {:<10} {:<10} {:<24} {}", "TASK", "NAME", "LICENSE", "INSTALLED", "MEASURED (3060)", "IN USE")];
    for task in TASKS {
        for name in names_for(reg, task) {
            let m = &reg[name];
            let installed = if missing_files(m, models_dir).is_empty() { "yes" } else { "no" };
            let measured = m.pointer(&format!("/measured/{task}")).and_then(Value::as_str).unwrap_or("-");
            let active = if current.get(task).and_then(Value::as_str) == Some(name) { "✓" } else { "" };
            out.push(format!("{:<9} {:<22} {:<10} {:<10} {:<24} {}", task, name, m.get("license").and_then(Value::as_str).unwrap_or("?"), installed, measured, active));
        }
    }
    out
}

pub fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg() -> Map<String, Value> {
        serde_json::from_str(r#"{"a":{"license":"Apache 2.0","files":["x/a.bin"],"generate":{"workflow":"wa.json","nodes":[{"type":"prompt","node_ids":["prompt"]}]},"edit":{"workflow":"we.json","nodes":[]},"measured":{"generate":"7 s/image"}},"b":{"license":"Apache 2.0","files":["x/missing.bin"],"generate":{"workflow":"wb.json","nodes":[{"type":"prompt","node_ids":["nope"]}]}}}"#).unwrap()
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parses_commands() {
        assert_eq!(parse(&s(&["set", "generate", "a"])), Ok(Cmd::Set { task: "generate".into(), name: "a".into() }));
        assert_eq!(parse(&s(&["list"])), Ok(Cmd::List));
        assert_eq!(parse(&s(&["refresh"])), Ok(Cmd::Refresh));
        assert_eq!(parse(&s(&[])), Ok(Cmd::Help));
        assert!(parse(&s(&["set", "draw", "a"])).unwrap_err().contains("generate or edit"));
        assert!(parse(&s(&["frobnicate"])).is_err());
    }

    #[test]
    fn apply_payload_has_workflow_and_nodes() {
        let p = apply_payload(&reg(), "generate", "a", |_| Ok(r#"{"prompt":{"class_type":"CLIPTextEncode","inputs":{"text":""}}}"#.into())).unwrap();
        assert_eq!(p["generate"]["name"], "a");
        assert_eq!(p["generate"]["workflow"]["prompt"]["class_type"], "CLIPTextEncode");
        assert_eq!(p["generate"]["nodes"][0]["type"], "prompt");
        assert_eq!(p["generate"]["guide"], "", "no guide in the registry: empty");
    }

    #[test]
    fn catalogue_has_every_usable_model_and_task() {
        let mut r = reg();
        r["a"]["generate"]["choose"] = "fast".into();
        let read = |_: &str| -> Result<String, String> { Ok(r#"{"prompt":{}}"#.into()) };
        let c = catalogue(&r, |m| m["files"][0] == "x/a.bin", read).unwrap();
        assert_eq!(c.as_object().unwrap().keys().collect::<Vec<_>>(), ["a"], "b is not usable");
        assert_eq!(c["a"]["generate"]["choose"], "fast");
        assert_eq!(c["a"]["generate"]["measured"], "7 s/image");
        assert_eq!(c["a"]["edit"]["choose"], "");
        assert!(c["a"]["generate"].get("name").is_none());
        assert!(c["a"]["generate"]["workflow"].is_object());
    }

    #[test]
    fn apply_payload_reads_the_guide() {
        let mut r = reg();
        r["a"]["generate"]["guide"] = "ga.md".into();
        let p = apply_payload(&r, "generate", "a", |f| Ok(if f == "ga.md" { "## Model a".into() } else { r#"{"prompt":{}}"#.into() })).unwrap();
        assert_eq!(p["generate"]["guide"], "## Model a");
        assert!(apply_payload(&r, "generate", "a", |f| if f == "ga.md" { Err("ga.md: missing".into()) } else { Ok(r#"{"prompt":{}}"#.into()) }).is_err());
    }

    #[test]
    fn apply_payload_refuses_wrong_task_unknown_model_and_bad_mapping() {
        let read = |_: &str| Ok(r#"{"prompt":{}}"#.to_string());
        assert!(apply_payload(&reg(), "edit", "b", read).unwrap_err().contains("for edit: a"));
        assert!(apply_payload(&reg(), "generate", "zz", read).unwrap_err().contains("unknown model"));
        assert!(apply_payload(&reg(), "generate", "b", read).unwrap_err().contains("'nope'"));
    }

    #[test]
    fn list_rows_show_install_state_speed_and_active() {
        let dir = std::env::temp_dir().join("ai-image-model-test");
        std::fs::create_dir_all(dir.join("x")).unwrap();
        std::fs::write(dir.join("x/a.bin"), b"1").unwrap();
        let r = rows(&reg(), &json!({"generate": "a", "edit": null}), &dir);
        assert_eq!(r.len(), 4);
        assert!(r[1].starts_with("generate  a ") && r[1].contains("yes") && r[1].contains("7 s/image") && r[1].ends_with('✓'), "{}", r[1]);
        assert!(r[2].contains(" b ") && r[2].contains("no") && !r[2].ends_with('✓'), "{}", r[2]);
        assert!(r[3].starts_with("edit") && !r[3].ends_with('✓'));
    }

    #[test]
    fn active_model_comes_from_the_diffusion_file() {
        let r: Map<String, Value> = serde_json::from_str(r#"{"a":{"files":["diffusion_models/a.st","vae/v.st"],"generate":{}},"b":{"files":["diffusion_models/b.st","vae/v.st"],"edit":{}}}"#).unwrap();
        assert_eq!(model_of(&r, "generate", Some("a.st")), Some("a"));
        assert_eq!(model_of(&r, "edit", Some("b.st")), Some("b"));
        assert_eq!(model_of(&r, "edit", Some("a.st")), None, "a cannot edit");
        assert_eq!(model_of(&r, "generate", Some("v.st")), None);
        assert_eq!(model_of(&r, "generate", None), None);
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
    }
}
