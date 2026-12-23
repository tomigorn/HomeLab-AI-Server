//! `web-vpn-engine`: add, remove and list search engines of the Web-VPN (host side, needs docker). Every new engine is tested from the VPN exit first.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;
use web_fetch::engines::{self, Config, Live, Verdict};

const USAGE: &str = "web-vpn-engine: search engines and profiles of the Web-VPN (engines.toml)

Usage (ai-server, folder ~/HomeLab-AI-Server/Docker/Web-VPN):
  sudo web-vpn-engine list [--all]                     profiles, engines and their live state (--all: every SearXNG engine name)
  sudo web-vpn-engine available                        every SearXNG engine name (same as list --all)
  sudo web-vpn-engine add <engine> --profile <p> [--query <q>]...
                                                       test <engine> from the VPN exit (3 queries), then add it to profile <p>
                                                       (a new profile is created) and apply it
  sudo web-vpn-engine remove <engine> [--profile <p>]  remove it from <p> (default: every profile) and apply
  sudo web-vpn-engine render [--print]                 settings.yml from engines.toml and searxng/base.yml again, apply
                                                       (--print: only show it, change nothing)
  web-vpn-engine --help

Options:
  --dir <path>   Web-VPN folder (default: the current folder)
  --query <q>    own test query instead of the defaults (give it 3 times)

An engine is refused when SearXNG does not know it, when it needs an account or an API key,
when the exit check fails, or when it answers fewer than 2 of 3 test queries with relevant results.
";

const SEARXNG: &str = "web-vpn-searxng";
const GLUETUN: &str = "web-vpn-gluetun";
const PROBE: &str = "web-vpn-engine-probe";
const PROBE_PORT: u16 = 8081;
const STATUS_URL: &str = "http://127.0.0.1:9401/status";
const DEFAULT_QUERIES: [&str; 3] = ["linux kernel release", "python documentation", "swiss weather forecast"];

/// Runs in SearXNG's own Python (stdin): the engine's default settings and `about.require_api_key`; with `--all` every engine name.
const META_SCRIPT: &str = r#"
import importlib, json, sys, yaml
s = yaml.safe_load(open("/usr/local/searxng/searx/settings.yml"))
if sys.argv[1] == "--all":
    print("\n".join(sorted(e["name"] for e in s["engines"])))
    sys.exit(0)
e = next((x for x in s["engines"] if x["name"] == sys.argv[1]), None)
if e is None:
    print(json.dumps({"found": False}))
    sys.exit(0)
try:
    about = getattr(importlib.import_module("searx.engines." + e["engine"]), "about", None)
except Exception:
    about = None
need = about.get("require_api_key") if isinstance(about, dict) else getattr(about, "require_api_key", None)
if isinstance(e.get("about"), dict) and e["about"].get("require_api_key") is not None:
    need = e["about"]["require_api_key"]
print(json.dumps({"found": True, "settings": e, "require_api_key": need}, default=str))
"#;

struct Args {
    cmd: String,
    engine: Option<String>,
    profile: Option<String>,
    queries: Vec<String>,
    all: bool,
    print: bool,
    dir: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args { cmd: String::new(), engine: None, profile: None, queries: vec![], all: false, print: false, dir: None };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match x.as_str() {
            "-h" | "--help" | "help" => a.cmd = "help".into(),
            "--profile" | "-p" => a.profile = Some(val("--profile")?),
            "--query" | "-q" => a.queries.push(val("--query")?),
            "--dir" => a.dir = Some(PathBuf::from(val("--dir")?)),
            "--all" => a.all = true,
            "--print" => a.print = true,
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s if a.cmd.is_empty() => a.cmd = s.to_string(),
            s if a.engine.is_none() => a.engine = Some(s.to_string()),
            s => return Err(format!("unexpected argument {s}")),
        }
    }
    Ok(a)
}

fn docker(args: &[&str]) -> Option<String> {
    let out = Command::new("docker").args(args).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn docker_stdin(args: &[&str], input: &str) -> Option<String> {
    let mut child = Command::new("docker").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    child.stdin.take()?.write_all(input.as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A SearXNG JSON search from inside gluetun's netns (SearXNG's own wget), so it leaves only through the tunnel.
fn searx(port: u16, query: &str, engines: &[String]) -> Option<serde_json::Value> {
    let url = web_fetch::api::searxng_url(&format!("http://127.0.0.1:{port}"), query, engines)?;
    let body = docker(&["exec", SEARXNG, "wget", "-q", "-T", "15", "-O-", url.as_str()])?;
    serde_json::from_str(&body).ok()
}

fn healthy(port: u16) -> bool {
    for _ in 0..60 {
        if docker(&["exec", SEARXNG, "wget", "-q", "-T", "3", "-O", "/dev/null", &format!("http://127.0.0.1:{port}/healthz")]).is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    false
}

fn exit_check() -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let body = rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(20)).build().ok()?;
        serde_json::from_slice::<serde_json::Value>(&c.get(STATUS_URL).send().await.ok()?.bytes().await.ok()?).ok()
    });
    match body {
        Some(s) if s["exit_check"] == "ok" => Ok(()),
        Some(s) => Err(format!("VPN exit check: {}", s["exit_check"].as_str().unwrap_or("unknown"))),
        None => Err(format!("Web-VPN status ({STATUS_URL}) not reachable: is the stack up?")),
    }
}

fn today() -> String {
    Command::new("date").arg("+%F").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn host_of(url: &str) -> &str {
    url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

fn first_result(answer: &Option<serde_json::Value>, engine: &str) -> String {
    let Some(a) = answer else { return "no answer".into() };
    let mine: Vec<&serde_json::Value> = a["results"].as_array().into_iter().flatten().filter(|r| r["engines"].as_array().is_some_and(|e| e.iter().any(|x| x == engine))).collect();
    let refused = a["unresponsive_engines"].as_array().into_iter().flatten().find(|u| u[0] == engine).and_then(|u| u[1].as_str());
    match (mine.first(), refused) {
        (Some(r), _) => format!("{} results, first: {} ({})", mine.len(), r["title"].as_str().unwrap_or("").chars().take(60).collect::<String>(), host_of(r["url"].as_str().unwrap_or(""))),
        (None, Some(why)) => format!("refused: {why}"),
        (None, None) => "no results".into(),
    }
}

struct Probe {
    dir: PathBuf,
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = docker(&["rm", "-f", PROBE]);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Temporary SearXNG in gluetun's netns with only this engine (same image, user, firewall rules and DNS as the real one).
fn start_probe(web_vpn: &Path, engine: &str, base: &str) -> Result<Probe, String> {
    let mini = Config::parse(&format!("[profiles.standard]\nengines = [\"{engine}\"]\n[engines.\"{engine}\"]\n"))?;
    let dir = std::env::temp_dir().join(format!("{PROBE}-{}", std::process::id()));
    let probe = Probe { dir: dir.clone() };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("settings.yml"), mini.render_settings(base)).map_err(|e| e.to_string())?;
    let _ = Command::new("chmod").args(["-R", "a+rX"]).arg(&dir).status();
    let image = docker(&["inspect", SEARXNG, "-f", "{{.Config.Image}}"]).ok_or(format!("{SEARXNG} not found: is the stack up?"))?;
    let _ = docker(&["rm", "-f", PROBE]);
    let (env_file, resolv, conf) = (web_vpn.join("secrets/searxng.env"), web_vpn.join("resolv.conf"), dir.display().to_string());
    let port = format!("GRANIAN_PORT={PROBE_PORT}");
    let run = [
        "run", "-d", "--rm", "--name", PROBE, "--network", &format!("container:{GLUETUN}"), "--user", "977:977",
        "--env-file", &env_file.display().to_string(), "-e", "GRANIAN_HOST=127.0.0.1", "-e", &port,
        "-v", &format!("{conf}:/etc/searxng:ro"), "-v", &format!("{}:/etc/resolv.conf:ro", resolv.display()),
        "--tmpfs", "/var/cache/searxng:uid=977,gid=977", "--tmpfs", "/tmp", "--read-only", "--cap-drop", "ALL",
        "--security-opt", "no-new-privileges:true", "--memory", "512m", image.trim(),
    ]
    .map(String::from);
    let run: Vec<&str> = run.iter().map(|s| s.as_str()).collect();
    docker(&run).ok_or("could not start the probe SearXNG")?;
    if !healthy(PROBE_PORT) {
        return Err("probe SearXNG did not come up".into());
    }
    Ok(probe)
}

fn apply(web_vpn: &Path, cfg: &Config, base: &str) -> Result<(), String> {
    // previous state for an undo: engines.toml.bak (README "Add a search engine", step 6)
    std::fs::copy(web_vpn.join("engines.toml"), web_vpn.join("engines.toml.bak")).map_err(|e| format!("engines.toml.bak: {e}"))?;
    // written in place (same inode): web-fetch has engines.toml bind-mounted as a single file
    std::fs::write(web_vpn.join("engines.toml"), cfg.text()).map_err(|e| format!("engines.toml: {e}"))?;
    std::fs::write(web_vpn.join("searxng/settings.yml"), cfg.render_settings(base)).map_err(|e| format!("settings.yml: {e}"))?;
    docker(&["restart", SEARXNG]).ok_or(format!("docker restart {SEARXNG} failed"))?;
    if !healthy(8080) {
        return Err(format!("{SEARXNG} not healthy after the restart: check `sudo docker logs {SEARXNG}`"));
    }
    Ok(())
}

const NEXT_SYNC: &str = "Next: copy the change into the repo and commit it (fastpi, ~/HomeLab-AI-Server):
  rsync -a ai-server-direct:HomeLab-AI-Server/Docker/Web-VPN/engines.toml Docker/Web-VPN/ && rsync -a ai-server-direct:HomeLab-AI-Server/Docker/Web-VPN/searxng/settings.yml Docker/Web-VPN/searxng/
  git add Docker/Web-VPN/engines.toml Docker/Web-VPN/searxng/settings.yml && git commit -m 'Web-VPN: <what changed>'";

fn list(web_vpn: &Path, cfg: &Config, base: &str, all: bool) -> Result<(), String> {
    if all {
        let names = docker_stdin(&["exec", "-i", "-w", "/usr/local/searxng", SEARXNG, ".venv/bin/python", "-", "--all"], META_SCRIPT).ok_or(format!("{SEARXNG} not reachable"))?;
        println!("{}", names.trim_end());
        println!("\nNext: sudo web-vpn-engine add <engine> --profile <profile>");
        return Ok(());
    }
    let engines = cfg.engines();
    let answer = exit_check().ok().and_then(|_| searx(8080, "weather forecast", &engines));
    let states = answer.as_ref().map(|a| engines::live(&engines, a)).unwrap_or_default();
    for p in cfg.profiles() {
        println!("{}{}", p.name, if p.restricted { " (restricted: sensitive queries go to standard)" } else { "" });
        for e in &p.engines {
            let state = match states.iter().find(|(n, _)| n == e).map(|(_, s)| s) {
                Some(Live::Results(n)) => format!("answers ({n} results)"),
                Some(Live::Refused(r)) => format!("refused: {r}"),
                Some(Live::Empty) => "no results".into(),
                None => "unknown (Web-VPN down or exit check failed)".into(),
            };
            println!("  {e:<12} {state}");
        }
    }
    println!("\nlive state: one test query \"weather forecast\" through the tunnel now");
    let current = std::fs::read_to_string(web_vpn.join("searxng/settings.yml")).unwrap_or_default();
    if current != cfg.render_settings(base) {
        println!("searxng/settings.yml does not match engines.toml: sudo web-vpn-engine render");
    }
    println!("Next: sudo web-vpn-engine add <engine> --profile <profile>   (names: sudo web-vpn-engine available)");
    Ok(())
}

fn add(web_vpn: &Path, cfg: &mut Config, base: &str, engine: &str, profile: &str, queries: &[String]) -> Result<(), String> {
    if cfg.profiles().iter().any(|p| p.name == profile && p.engines.iter().any(|e| e == engine)) {
        return Err(format!("{engine} is already in profile {profile}"));
    }
    exit_check().map_err(|e| format!("not tested, nothing changed: {e}"))?;
    let meta = docker_stdin(&["exec", "-i", "-w", "/usr/local/searxng", SEARXNG, ".venv/bin/python", "-", engine], META_SCRIPT)
        .and_then(|o| serde_json::from_str::<serde_json::Value>(o.trim().lines().last().unwrap_or("")).ok())
        .ok_or(format!("could not read SearXNG's engine list from {SEARXNG}"))?;
    if let Some(why) = engines::needs_account(&meta) {
        return Err(format!("refused {engine}: {why}"));
    }
    let queries: Vec<String> = if queries.len() == 3 { queries.to_vec() } else { DEFAULT_QUERIES.map(String::from).to_vec() };
    let live_already = cfg.engines().iter().any(|e| e == engine);
    println!("Testing {engine} from the VPN exit ({} queries){}...", queries.len(), if live_already { ", live SearXNG" } else { ", temporary SearXNG" });
    let _probe = if live_already { None } else { Some(start_probe(web_vpn, engine, base)?) };
    let port = if live_already { 8080 } else { PROBE_PORT };
    let one = [engine.to_string()];
    let mut answers = Vec::new();
    for (i, q) in queries.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(Duration::from_secs(3));
        }
        let a = searx(port, q, &one);
        println!("  {}. \"{q}\": {}", i + 1, first_result(&a, engine));
        answers.push(a);
    }
    drop(_probe);
    let qrefs: Vec<&str> = queries.iter().map(|q| q.as_str()).collect();
    let (answered, relevant) = match engines::judge(engine, &qrefs, &answers) {
        Verdict::Accept { answered, relevant } => (answered, relevant),
        Verdict::Blocked(r) => return Err(format!("refused {engine}: blocked from the VPN exit ({r}); nothing changed")),
        Verdict::NoResults => return Err(format!("refused {engine}: no results from the VPN exit; nothing changed")),
        Verdict::NotRelevant { answered } => return Err(format!("refused {engine}: answered {answered} of 3, but fewer than 2 with relevant results; nothing changed")),
    };
    let checked = format!("{}: {answered} of 3 test queries answered, {relevant} relevant, from the VPN exit", today());
    cfg.add(engine, profile, &checked)?;
    apply(web_vpn, cfg, base)?;
    let check = searx(8080, &queries[0], &one);
    println!("Added {engine} to profile {profile} ({answered} of 3 answered, {relevant} relevant). SearXNG restarted; live: {}", first_result(&check, engine));
    println!("{NEXT_SYNC}");
    Ok(())
}

fn web_vpn_dir(given: Option<PathBuf>) -> Result<PathBuf, String> {
    let dir = given.or_else(|| std::env::current_dir().ok()).unwrap_or_default();
    if dir.join("engines.toml").is_file() && dir.join("searxng/base.yml").is_file() {
        Ok(dir)
    } else {
        Err(format!("{} has no engines.toml and searxng/base.yml: run it in ~/HomeLab-AI-Server/Docker/Web-VPN or pass --dir", dir.display()))
    }
}

fn run_cmd(a: Args) -> Result<(), String> {
    let web_vpn = web_vpn_dir(a.dir)?;
    let mut cfg = Config::parse(&std::fs::read_to_string(web_vpn.join("engines.toml")).map_err(|e| e.to_string())?).map_err(|e| format!("engines.toml: {e}"))?;
    let base = std::fs::read_to_string(web_vpn.join("searxng/base.yml")).map_err(|e| format!("searxng/base.yml: {e}"))?;
    match (a.cmd.as_str(), a.engine.as_deref()) {
        ("list", None) => list(&web_vpn, &cfg, &base, a.all),
        ("available", None) => list(&web_vpn, &cfg, &base, true),
        ("add", Some(e)) => {
            let profile = a.profile.ok_or("add needs --profile <profile> (e.g. standard or dmca)")?;
            if !a.queries.is_empty() && a.queries.len() != 3 {
                return Err("give --query exactly 3 times, or not at all".into());
            }
            add(&web_vpn, &mut cfg, &base, e, &profile, &a.queries)
        }
        ("remove", Some(e)) => {
            cfg.remove(e, a.profile.as_deref())?;
            apply(&web_vpn, &cfg, &base)?;
            println!("Removed {e} from {}. SearXNG restarted.", a.profile.as_deref().map_or("every profile".to_string(), |p| format!("profile {p}")));
            println!("{NEXT_SYNC}");
            Ok(())
        }
        ("render", None) if a.print => {
            print!("{}", cfg.render_settings(&base));
            Ok(())
        }
        ("render", None) => {
            apply(&web_vpn, &cfg, &base)?;
            println!("searxng/settings.yml rendered from engines.toml, SearXNG restarted.\nNext: sudo web-vpn-engine list");
            Ok(())
        }
        (c, _) => Err(format!("unknown or incomplete command `{c}`")),
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let a = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\nNext: web-vpn-engine --help");
            return ExitCode::FAILURE;
        }
    };
    if a.cmd.is_empty() || a.cmd == "help" {
        print!("{USAGE}");
        return if a.cmd.is_empty() { ExitCode::FAILURE } else { ExitCode::SUCCESS };
    }
    match run_cmd(a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            eprintln!("Next: sudo web-vpn-engine list   (help: web-vpn-engine --help)");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn add_arguments_are_parsed() {
        let a = parse(&args("add yandex --profile dmca --query a -q b --query c")).unwrap();
        assert_eq!((a.cmd.as_str(), a.engine.as_deref(), a.profile.as_deref(), a.queries.len()), ("add", Some("yandex"), Some("dmca"), 3));
    }

    #[test]
    fn bad_arguments_are_errors() {
        assert!(parse(&args("add yandex --profile")).is_err());
        assert!(parse(&args("add yandex extra more")).is_err());
        assert!(parse(&args("list --bogus")).is_err());
        assert_eq!(parse(&args("--help")).unwrap().cmd, "help");
    }

    #[test]
    fn first_result_names_the_refusal() {
        let a = Some(serde_json::json!({"results": [], "unresponsive_engines": [["google", "CAPTCHA"]]}));
        assert_eq!(first_result(&a, "google"), "refused: CAPTCHA");
        let a = Some(serde_json::json!({"results": [{"title": "Kernel", "url": "https://www.kernel.org/x", "engines": ["yandex"]}]}));
        assert_eq!(first_result(&a, "yandex"), "1 results, first: Kernel (www.kernel.org)");
    }
}
