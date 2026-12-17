use ai_image_model::{Cmd, HELP, apply_payload, b64, catalogue, missing_files, names_for, parse, rows};
use serde_json::{Map, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

struct Ctx {
    repo: PathBuf,
    models_dir: PathBuf,
    reg: Map<String, Value>,
}

fn ctx() -> Result<Ctx, String> {
    let repo = PathBuf::from(std::env::var("AI_IMAGE_REPO").unwrap_or_else(|_| "/home/ai/HomeLab-AI-Server".into()));
    let comfy = repo.join("Docker/ComfyUI");
    let env = std::fs::read_to_string(comfy.join(".env")).unwrap_or_default();
    let models_dir = env.lines().find_map(|l| l.strip_prefix("MODELS_DIR=")).unwrap_or("/srv/models/comfyui").trim().to_string();
    let text = std::fs::read_to_string(comfy.join("models.json")).map_err(|e| format!("{}: {e}", comfy.join("models.json").display()))?;
    let reg = serde_json::from_str::<Value>(&text).map_err(|e| format!("models.json: {e}"))?.as_object().cloned().ok_or("models.json: not an object")?;
    Ok(Ctx { repo, models_dir: PathBuf::from(models_dir), reg })
}

/// image_setup.py inside the open-webui container (Open WebUI's own API and image code).
fn setup(c: &Ctx, args: &[&str], apply: Option<&Value>) -> Result<String, String> {
    let script = std::fs::read(c.repo.join("Docker/Open-WebUI/functions/image_setup.py")).map_err(|e| format!("image_setup.py: {e}"))?;
    let mut cmd = Command::new("docker");
    cmd.args(["exec", "-i", "-w", "/app/backend", "-e", "PYTHONPATH=/app/backend", "-e", "GLOBAL_LOG_LEVEL=ERROR"]);
    let env;
    if let Some(a) = apply {
        env = format!("IMAGE_APPLY={}", b64(a.to_string().as_bytes()));
        cmd.args(["-e", &env]);
    }
    cmd.args(["open-webui", "python", "-"]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("docker: {e} (run with sudo)"))?;
    child.stdin.take().ok_or("no stdin")?.write_all(&script).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        if let Some(line) = stdout.lines().last().filter(|l| !l.trim().is_empty()) {
            return Err(line.trim().to_string());
        }
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("image_setup.py failed").trim().to_string());
    }
    Ok(stdout.lines().last().unwrap_or("").to_string())
}

/// {"generate": name|null, "edit": name|null} from the diffusion files of the stored workflows.
fn current(c: &Ctx) -> Result<Value, String> {
    let v: Value = serde_json::from_str(&setup(c, &["get"], None)?).map_err(|e| format!("image_setup.py get: {e}"))?;
    let mut out = serde_json::Map::new();
    for t in ai_image_model::TASKS {
        out.insert(t.into(), ai_image_model::model_of(&c.reg, t, v.get(t).and_then(Value::as_str)).map_or(Value::Null, |n| Value::String(n.into())));
    }
    Ok(Value::Object(out))
}

/// The task's workflow and guide (the default model), the reviewer's checklist (prompting/review.md) and every installed model to choose from per image.
fn payload(c: &Ctx, task: &str, name: &str) -> Result<Value, String> {
    let dir = c.repo.join("Docker/ComfyUI");
    let read = |p: &str| std::fs::read_to_string(dir.join(p)).map_err(|e| format!("{p}: {e}"));
    let mut v = apply_payload(&c.reg, task, name, read)?;
    v["review"] = Value::String(read("prompting/review.md")?);
    v["models"] = catalogue(&c.reg, |m| missing_files(m, &c.models_dir).is_empty(), read)?;
    Ok(v)
}

/// Sends the guides (and workflows) of the models in use again: after editing prompting/*.md.
fn refresh(c: &Ctx) -> Result<(), String> {
    let cur = current(c)?;
    let mut all = Map::new();
    for t in ai_image_model::TASKS {
        if let Some(name) = cur.get(t).and_then(Value::as_str) {
            for (k, v) in payload(c, t, name)?.as_object().cloned().unwrap_or_default() {
                all.insert(k, v);
            }
            println!("{t:<9} {name}: guide prompting/{name}.{t}.md");
        }
    }
    if all.is_empty() {
        return Err("no image model in use; first: sudo ai-image-model set generate <name>".into());
    }
    setup(c, &["apply"], Some(&Value::Object(all)))?;
    println!("✓ guides loaded (chat presets, reviewer, button names). Nothing restarts.");
    Ok(())
}

fn verb(task: &str) -> &'static str {
    if task == "generate" { "makes new images" } else { "changes uploaded photos" }
}

fn set(c: &Ctx, task: &str, name: &str) -> Result<(), String> {
    let m = c.reg.get(name).ok_or_else(|| format!("unknown model '{name}'; for {task}: {}", names_for(&c.reg, task).join(", ")))?;
    let missing = missing_files(m, &c.models_dir);
    if !missing.is_empty() {
        return Err(format!("{name} is not installed (missing {}); download: cd ~/HomeLab-AI-Server/Docker/ComfyUI && sudo bash models.sh", missing.join(", ")));
    }
    let new = payload(c, task, name)?;
    let before = current(c)?;
    let old = before.get(task).and_then(Value::as_str).map(str::to_string);
    if old.as_deref() == Some(name) {
        println!("{name} already {} (nothing changed).", verb(task));
        println!("Next: sudo ai-image-model test {task}");
        return Ok(());
    }
    println!("Switching {task}: {} -> {name} (Open WebUI setting; nothing restarts, ComfyUI loads the model with the next image)", old.as_deref().unwrap_or("none"));
    setup(c, &["apply"], Some(&new))?;
    println!("Test image ({task}, waits for the GPU like a chat)...");
    match setup(c, &["test", task], None) {
        Ok(out) => {
            let secs = out.strip_prefix("ok ").unwrap_or("?");
            println!("✓ {name} now {} (test image {secs} s).", verb(task));
            println!("Next: sudo ai-image-model list");
            Ok(())
        }
        Err(e) => {
            eprintln!("✗ test image failed: {e}");
            match old {
                Some(o) => {
                    setup(c, &["apply"], Some(&payload(c, task, &o)?))?;
                    Err(format!("rolled back: {o} {} again. Check: sudo docker logs --tail 50 comfyui", verb(task)))
                }
                None => Err("no earlier model to roll back to. Check: sudo docker logs --tail 50 comfyui".into()),
            }
        }
    }
}

fn run(cmd: Cmd) -> Result<(), String> {
    if cmd == Cmd::Help {
        println!("{HELP}");
        return Ok(());
    }
    let c = ctx()?;
    match cmd {
        Cmd::List => {
            let cur = current(&c).unwrap_or(Value::Null);
            for r in rows(&c.reg, &cur, &c.models_dir) {
                println!("{r}");
            }
            println!("\nNext: sudo ai-image-model set generate|edit <name>");
        }
        Cmd::Show => {
            let cur = current(&c)?;
            for t in ai_image_model::TASKS {
                println!("{t:<9} {}", cur.get(t).and_then(Value::as_str).unwrap_or("none"));
            }
            println!("\nNext: sudo ai-image-model list");
        }
        Cmd::Set { task, name } => set(&c, &task, &name)?,
        Cmd::Refresh => refresh(&c)?,
        Cmd::Test { task } => {
            let out = setup(&c, &["test", &task], None)?;
            println!("✓ test image ({task}) {} s", out.strip_prefix("ok ").unwrap_or("?"));
        }
        Cmd::Help => {}
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = match parse(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\nNext: ai-image-model --help");
            return ExitCode::from(2);
        }
    };
    match run(cmd) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            if !Path::new("/var/run/docker.sock").exists() {
                eprintln!("(docker not found: run this on ai-server)");
            }
            ExitCode::FAILURE
        }
    }
}
