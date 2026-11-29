//! Optional hook bridge. Configuration is opt-in; normal discovery never writes it.
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::procs::Proc;
use serde_json::{Value, json};

const OWNER: &str = "zj-sidebar session tracking";
const COMMON: &[&str] = &["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"];

fn ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn root() -> Result<PathBuf, String> {
    Ok(std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("helper has no parent directory")?
        .join("session-tracking"))
}

fn config_path(kind: &str) -> Result<PathBuf, String> {
    let home = crate::home_dir().ok_or("cannot find home directory")?;
    match kind {
        "codex" => Ok(crate::codex_home()
            .ok_or("cannot find CODEX_HOME")?
            .join("hooks.json")),
        "claude" => Ok(std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".claude"))
            .join("settings.json")),
        _ => Err("agent must be codex or claude".into()),
    }
}

fn read_json(path: &Path) -> Result<Value, String> {
    let s = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(s.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn read_config(path: &Path) -> Result<Value, String> {
    match read_json(path) {
        Ok(v) if v.is_object() => Ok(v),
        Ok(_) => Err("configuration must be a JSON object; left unchanged".into()),
        Err(_) if !path.exists() => Ok(json!({})),
        Err(e) => Err(e),
    }
}

fn owned(handler: &Value) -> bool {
    handler.get("statusMessage").and_then(Value::as_str) == Some(OWNER)
        && handler
            .get("command")
            .and_then(Value::as_str)
            .is_some_and(|c| c.contains("tracking-hook "))
}

fn command(exe: &Path, kind: &str) -> Result<String, String> {
    let s = exe.to_str().ok_or("helper path is not UTF-8")?;
    if s.contains(['\n', '\r', '"', '\'', '$', '`', '%']) {
        return Err(
            "helper path contains unsupported shell characters; use a simple installation path"
                .into(),
        );
    }
    let s = s.replace('\\', "/");
    if cfg!(windows) {
        Ok(format!(
            "powershell.exe -NoProfile -NonInteractive -Command \"& '{s}' tracking-hook {kind}\""
        ))
    } else {
        Ok(format!("\"{s}\" tracking-hook {kind}"))
    }
}

fn events(kind: &str) -> Vec<&'static str> {
    let mut events = COMMON.to_vec();
    if kind == "claude" {
        events.push("CwdChanged");
    }
    events
}

/// Remove only our handlers, even if a user merged their handlers into our group.
fn patch(config: &mut Value, kind: &str, install: bool, exe: &Path) -> Result<(), String> {
    if !config.is_object() {
        return Err("configuration must be an object".into());
    }
    if config.get("hooks").is_none() {
        if !install {
            return Ok(());
        }
        config["hooks"] = json!({});
    }
    let hooks = config
        .get_mut("hooks")
        .and_then(Value::as_object_mut)
        .ok_or("hooks must be an object; left unchanged")?;
    // Validate before mutating. Never discard malformed, user-owned configuration.
    for groups in hooks.values() {
        let groups = groups
            .as_array()
            .ok_or("hook events must contain arrays; left unchanged")?;
        for group in groups {
            if !group.is_object() || !group.get("hooks").is_some_and(Value::is_array) {
                return Err("hook groups must contain hooks arrays; left unchanged".into());
            }
        }
    }
    for groups in hooks.values_mut() {
        let groups = groups.as_array_mut().unwrap();
        for group in groups.iter_mut() {
            group["hooks"].as_array_mut().unwrap().retain(|h| !owned(h));
        }
        groups.retain(|g| !g["hooks"].as_array().unwrap().is_empty());
    }
    hooks.retain(|_, groups| !groups.as_array().unwrap().is_empty());
    if install {
        let command = command(exe, kind)?;
        for event in events(kind) {
            hooks
                .entry(event)
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "hooks": [{ "type": "command", "command": command,
                        "timeout": 3, "statusMessage": OWNER }]
                }));
        }
    }
    Ok(())
}

/// Same-directory rename replaces the file atomically on Unix and Windows.
/// Readers see either complete snapshot; a failed replacement leaves the old file intact.
fn replace(path: &Path, bytes: &[u8], backup: bool) -> Result<(), String> {
    let parent = path.parent().ok_or("no parent directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let nonce = format!("{}-{}", std::process::id(), ms());
    let temp = path.with_extension(format!("zjsb-{nonce}.tmp"));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| e.to_string())?;
    drop(f);
    let previous = path.with_extension(format!("zjsb-{nonce}.bak"));
    let exists = path.exists();
    if exists && backup {
        fs::copy(path, &previous).map_err(|e| e.to_string())?;
    }
    if let Err(e) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(e.to_string());
    }
    Ok(())
}

fn mutate(path: &Path, kind: &str, install: bool, exe: &Path) -> Result<(), String> {
    fs::create_dir_all(path.parent().ok_or("no config parent")?).map_err(|e| e.to_string())?;
    let lock_path = path.with_extension("zjsb.lock");
    // Fail instead of racing two sidebar instances or another installer.
    let lock = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
        .map_err(|e| format!("configuration is busy ({}): {e}", lock_path.display()))?;
    let result = (|| {
        let original = read_config(path)?;
        let mut next = original.clone();
        patch(&mut next, kind, install, exe)?;
        if original != next {
            let mut bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
            bytes.push(b'\n');
            if read_config(path)? != original {
                return Err("configuration changed during setup; retry".into());
            }
            replace(path, &bytes, true)?;
        }
        Ok(())
    })();
    drop(lock);
    let _ = fs::remove_file(lock_path);
    result
}

fn configured(config: &Value, kind: &str, exe: &Path) -> bool {
    let Ok(cmd) = command(exe, kind) else {
        return false;
    };
    events(kind).iter().all(|event| {
        config
            .get("hooks")
            .and_then(|h| h.get(*event))
            .and_then(Value::as_array)
            .is_some_and(|groups| {
                groups.iter().any(|g| {
                    g.get("hooks").and_then(Value::as_array).is_some_and(|hs| {
                        hs.iter().any(|h| {
                            owned(h)
                                && h.get("command").and_then(Value::as_str) == Some(&cmd)
                                && h.get("type").and_then(Value::as_str) == Some("command")
                                && g.get("matcher")
                                    .and_then(Value::as_str)
                                    .is_none_or(str::is_empty)
                        })
                    })
                })
            })
    })
}

pub(crate) fn agent_output(kind: &str, args: &[&str]) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    let names = if cfg!(windows) {
        vec![format!("{kind}.exe"), format!("{kind}.cmd")]
    } else {
        vec![kind.to_string()]
    };
    let exe = std::env::split_paths(&path)
        .flat_map(|p| names.iter().map(move |n| p.join(n)))
        .find(|p| p.is_file())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().ok()?;
    let started = std::time::Instant::now();
    loop {
        if child.try_wait().ok()?.is_some() {
            let out = child.wait_with_output().ok()?;
            let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return (out.status.success() && !version.is_empty()).then_some(version);
        }
        if started.elapsed() > std::time::Duration::from_secs(2) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn agent_version(kind: &str) -> Option<String> {
    agent_output(kind, &["--version"])
}

pub fn cli(action: &str, kind: Option<&str>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if action != "status" {
        let kind = kind.ok_or("specify codex or claude")?;
        if !["install", "repair", "uninstall"].contains(&action) {
            return Err("unknown tracking action".into());
        }
        mutate(&config_path(kind)?, kind, action != "uninstall", &exe)?;
        if action == "uninstall"
            && let Ok(entries) = fs::read_dir(root()?)
        {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name
                    .strip_prefix(&format!("{kind}-"))
                    .and_then(|n| n.strip_suffix(".json"))
                    .is_some_and(|n| n == "observed" || n.parse::<u32>().is_ok())
                {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
    let kinds = ["claude", "codex"];
    let entries: Vec<Value> = kinds
        .iter()
        .map(|kind| {
            match config_path(kind).and_then(|path| {
                let config = read_config(&path)?;
                let modified = fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let observed = read_json(&root()?.join(format!("{kind}-observed.json")))
                    .ok()
                    .filter(|v| v["updated_ms"].as_u64().is_some_and(|t| t >= modified));
                Ok(
                    json!({ "kind": kind, "configured": configured(&config, kind, &exe),
                "path": path, "version": agent_version(kind),
                "observed_ms": observed.and_then(|v| v.get("updated_ms").cloned()),
                "disabled": config.get("disableAllHooks").and_then(Value::as_bool).unwrap_or(false),
                "review_required": *kind == "codex" }),
                )
            }) {
                Ok(v) => v,
                Err(e) => json!({ "kind": kind, "configured": false, "error": e }),
            }
        })
        .collect();
    println!("{}", json!({ "agents": entries }));
    Ok(())
}

fn is_agent(p: &Proc, kind: &str) -> bool {
    let exe = p.exe.trim_end_matches(".exe");
    if exe == kind || (kind == "claude" && exe == "claude-code") {
        return true;
    }
    if ["node", "bun"].contains(&exe) {
        return crate::procs::cmdline(p).is_some_and(|c| {
            let c = c.replace('\\', "/").to_lowercase();
            c.contains(if kind == "codex" {
                "@openai/codex/"
            } else {
                "@anthropic-ai/claude-code/"
            })
        });
    }
    false
}

fn agent_ancestor(all: &[Proc], start: u32, kind: &str) -> Option<u32> {
    let by_pid: HashMap<_, _> = all.iter().map(|p| (p.pid, p)).collect();
    let mut seen = HashSet::new();
    let mut pid = start;
    while seen.insert(pid) {
        let p = by_pid.get(&pid)?;
        if is_agent(p, kind) {
            return Some(pid);
        }
        pid = p.ppid;
    }
    None
}

struct RecordLock {
    path: PathBuf,
    _file: std::fs::File,
}
impl Drop for RecordLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn update_record(dir: &Path, kind: &str, pid: u32, input: &Value) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let lock_path = dir.join(format!("{kind}-{pid}.lock"));
    let started = std::time::Instant::now();
    let _lock = loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(file) => {
                break RecordLock {
                    path: lock_path.clone(),
                    _file: file,
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::metadata(&lock_path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age.as_secs() > 5)
                {
                    let _ = fs::remove_file(&lock_path);
                }
                if started.elapsed().as_millis() > 250 {
                    return Err("session record busy".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    write_record(dir, kind, pid, input)
}

fn write_record(dir: &Path, kind: &str, pid: u32, input: &Value) -> Result<(), String> {
    let event = input
        .get("hook_event_name")
        .and_then(Value::as_str)
        .ok_or("missing event")?;
    let id = input
        .get("session_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("missing session id")?;
    let path = dir.join(format!("{kind}-{pid}.json"));
    if event == "SessionEnd" {
        // A late SessionEnd for A must not remove the new session B in the same process.
        if read_json(&path)
            .ok()
            .is_some_and(|v| v.get("id").and_then(Value::as_str) == Some(id))
        {
            let _ = fs::remove_file(path);
        }
        return Ok(());
    }
    if !events(kind).contains(&event) {
        return Ok(());
    }
    let cwd = input
        .get("new_cwd")
        .or_else(|| input.get("cwd"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("missing cwd")?;
    let value = json!({ "kind": kind, "pid": pid, "id": id, "cwd": cwd,
        "process_start": crate::procs::started(pid),
        "source": "hook", "updated_ms": ms() });
    replace(&path, &serde_json::to_vec(&value).unwrap(), false)?;
    replace(
        &dir.join(format!("{kind}-observed.json")),
        &serde_json::to_vec(&json!({"updated_ms": ms()})).unwrap(),
        false,
    )
}

/// Hooks are observational: no stdout (which could be injected into model context)
/// and no failure exit code that could interrupt the agent.
pub fn hook(kind: &str) {
    let result = (|| -> Result<(), String> {
        config_path(kind)?;
        let mut bytes = Vec::new();
        std::io::stdin()
            .take(1024 * 1024)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let input: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let all = crate::procs::list();
        let pid = agent_ancestor(&all, std::process::id(), kind).ok_or("no agent ancestor")?;
        update_record(&root()?, kind, pid, &input)
    })();
    if let Err(e) = result {
        eprintln!("zj-sidebar tracking: {e}");
    }
}

pub fn live(all: &[Proc]) -> HashMap<u32, Value> {
    let Ok(dir) = root() else {
        return HashMap::new();
    };
    let mut found = HashMap::new();
    let Ok(entries) = fs::read_dir(&dir) else {
        return found;
    };
    for entry in entries.flatten().take(4096) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((kind, pid)) = name.strip_suffix(".json").and_then(|n| n.split_once('-')) else {
            continue;
        };
        if !["claude", "codex"].contains(&kind) {
            continue;
        }
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        if !all.iter().any(|p| p.pid == pid && is_agent(p, kind)) {
            let _ = fs::remove_file(path);
            continue;
        }
        if let Ok(v) = read_json(&path)
            && v.get("pid").and_then(Value::as_u64) == Some(pid as u64)
            && v.get("kind").and_then(Value::as_str) == Some(kind)
            && v.get("process_start")
                .and_then(Value::as_str)
                .is_some_and(|start| crate::procs::started(pid).as_deref() == Some(start))
        {
            found.insert(pid, v);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_repair_and_uninstall_preserve_user_hooks() {
        let mut v = json!({"theme":"dark","hooks":{"SessionStart":[{"matcher":"resume","hooks":[
            {"type":"command","command":"user-hook"}]}]}});
        let original = v.clone();
        let exe = Path::new("/some path/zjsb-helper");
        patch(&mut v, "codex", true, exe).unwrap();
        assert!(configured(&v, "codex", exe));
        let installed = v.clone();
        patch(&mut v, "codex", true, exe).unwrap();
        assert_eq!(installed, v);
        // Preserve another handler added into a group installed by us.
        v["hooks"]["Stop"][0]["hooks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"command","command":"other"}));
        patch(&mut v, "codex", false, exe).unwrap();
        assert_eq!(v["theme"], original["theme"]);
        assert_eq!(
            v["hooks"]["SessionStart"],
            original["hooks"]["SessionStart"]
        );
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "other");
        assert!(!configured(&v, "codex", exe));
    }

    #[test]
    fn invalid_user_config_is_not_overwritten() {
        let mut v = json!({"hooks":{"Stop":"custom"}});
        let before = v.clone();
        assert!(patch(&mut v, "claude", true, Path::new("/helper")).is_err());
        assert_eq!(before, v);
    }

    #[test]
    fn switching_and_late_end_preserve_current_directory() {
        let dir = std::env::temp_dir().join(format!("zjsb-test-{}-{}", std::process::id(), ms()));
        fs::create_dir_all(&dir).unwrap();
        let input = |id: &str, cwd: &str, event: &str| json!({"session_id":id,"cwd":cwd,"hook_event_name":event});
        let path = dir.join("codex-42.json");
        for (id, cwd) in [("A", "/a"), ("B", "/b"), ("A", "/a")] {
            update_record(&dir, "codex", 42, &input(id, cwd, "SessionStart")).unwrap();
            assert_eq!(read_json(&path).unwrap()["cwd"], cwd);
        }
        update_record(&dir, "codex", 42, &input("B", "/b", "SessionEnd")).unwrap();
        assert_eq!(read_json(&path).unwrap()["id"], "A");
        update_record(&dir, "codex", 42, &input("A", "/a", "SessionEnd")).unwrap();
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn file_install_has_backup_and_rejects_broken_json() {
        let dir =
            std::env::temp_dir().join(format!("zjsb-config-test-{}-{}", std::process::id(), ms()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, b"{\"theme\":\"dark\"}").unwrap();
        mutate(&path, "claude", true, Path::new("/helper")).unwrap();
        assert!(configured(
            &read_json(&path).unwrap(),
            "claude",
            Path::new("/helper")
        ));
        assert!(
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|p| p.path().extension().is_some_and(|e| e == "bak"))
        );
        fs::write(&path, b"broken JSON").unwrap();
        assert!(mutate(&path, "claude", true, Path::new("/helper")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken JSON");
        fs::remove_dir_all(dir).unwrap();
    }

    // Subprocess fixtures exercise the actual hook stdin, process ancestry,
    // process start-time validation and registry reads without launching an LLM.
    #[test]
    #[ignore]
    fn hook_fixture() {
        hook("codex");
    }

    #[test]
    #[ignore]
    fn agent_fixture() {
        use std::process::{Command, Stdio};
        let dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let helper = dir.join(if cfg!(windows) {
            "helper.exe"
        } else {
            "helper"
        });
        for cwd in ["/a", "/b", "/a"] {
            let invocation = command(&helper, "codex").unwrap().replace(
                "tracking-hook codex",
                "--exact tracking::tests::hook_fixture --ignored",
            );
            let mut cmd = if cfg!(windows) {
                let mut cmd = Command::new("powershell.exe");
                cmd.args(["-NoProfile", "-NonInteractive", "-Command", &invocation]);
                cmd
            } else {
                let mut cmd = Command::new("sh");
                cmd.args(["-c", &invocation]);
                cmd
            };
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(
                    serde_json::to_string(&json!({
                        "hook_event_name":"SessionStart", "session_id":cwd, "cwd":cwd
                    }))
                    .unwrap()
                    .as_bytes(),
                )
                .unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                out.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let live = live(&crate::procs::list());
            assert_eq!(live[&std::process::id()]["cwd"], cwd);
        }
        let record = root()
            .unwrap()
            .join(format!("codex-{}.json", std::process::id()));
        let mut stale = read_json(&record).unwrap();
        stale["process_start"] = json!("previous process with reused PID");
        fs::write(&record, serde_json::to_vec(&stale).unwrap()).unwrap();
        assert!(!live(&crate::procs::list()).contains_key(&std::process::id()));
    }

    #[test]
    fn hook_bridge_uses_live_process_identity() {
        let dir =
            std::env::temp_dir().join(format!("zjsb-process-test-{}-{}", std::process::id(), ms()));
        fs::create_dir_all(&dir).unwrap();
        let exe = std::env::current_exe().unwrap();
        let agent = dir.join(if cfg!(windows) { "codex.exe" } else { "codex" });
        let helper = dir.join(if cfg!(windows) {
            "helper.exe"
        } else {
            "helper"
        });
        fs::copy(&exe, &agent).unwrap();
        fs::copy(&exe, &helper).unwrap();
        let out = std::process::Command::new(&agent)
            .args(["--exact", "tracking::tests::agent_fixture", "--ignored"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
