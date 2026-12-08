//! Persist native session names without starting an agent turn.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub fn decode_title(hex: &str) -> Result<String, String> {
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("invalid encoded session name".into());
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|byte| u8::from_str_radix(byte, 16).ok())
                .ok_or("invalid encoded session name")
        })
        .collect::<Result<Vec<_>, _>>()?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

pub fn rename(kind: &str, id: &str, cwd: &str, title: &str, codex: &str) -> Result<(), String> {
    if !crate::is_uuid(id) {
        return Err("invalid session ID".into());
    }
    let title = title.trim();
    if title.is_empty() || title.chars().any(char::is_control) {
        return Err("title must be non-empty and on one line".into());
    }
    match kind {
        "claude" => {
            let projects = crate::claude_projects().ok_or("cannot find Claude projects directory")?;
            rename_claude(&projects, cwd, id, title)
        }
        "codex" => codex_request(codex, "thread/name/set", json!({"threadId":id, "name":title})),
        _ => Err("unknown session kind".into()),
    }
}

pub fn archive(kind: &str, id: &str, cwd: &str, codex: &str) -> Result<(), String> {
    if !crate::is_uuid(id) {
        return Err("expected a session UUID".into());
    }
    match kind {
        "codex" => codex_request(codex, "thread/archive", json!({"threadId":id})),
        "claude" => {
            let projects = crate::claude_projects().ok_or("cannot find Claude projects directory")?;
            let transcript = claude_path(&projects, cwd, id)?;
            let hidden = transcript
                .parent()
                .ok_or("invalid transcript path")?
                .join(".zjsb-hidden");
            fs::create_dir_all(&hidden).map_err(|e| e.to_string())?;
            OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(hidden.join(id))
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Err("unknown session type".into()),
    }
}

fn claude_path(projects: &Path, cwd: &str, id: &str) -> Result<PathBuf, String> {
    let key: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let file = format!("{id}.jsonl");
    let expected = projects.join(&key).join(&file);
    if expected.is_file() {
        return Ok(expected);
    }
    // Locate the same UUID across project directories for canonical paths/worktrees.
    let mut matches = fs::read_dir(projects).map_err(|e| e.to_string())?.flatten()
        .map(|e| e.path().join(&file)).filter(|p| p.is_file());
    let path = matches.next().ok_or("Claude session file not found")?;
    if matches.next().is_some() {
        return Err("multiple transcripts match this session".into());
    }
    Ok(path)
}

fn rename_claude(projects: &Path, cwd: &str, id: &str, title: &str) -> Result<(), String> {
    // Matches Anthropic's Agent SDK rename_session: append a custom-title record.
    // Open the existing transcript only; a deleted session must never be recreated.
    let path = claude_path(projects, cwd, id)?;
    let mut file = OpenOptions::new().read(true).append(true).open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len == 0 {
        return Err("Claude session file is empty".into());
    }
    let mut data = Vec::new();
    file.seek(SeekFrom::End(-1)).map_err(|e| e.to_string())?;
    let mut last = [0];
    file.read_exact(&mut last).map_err(|e| e.to_string())?;
    if last[0] != b'\n' {
        data.push(b'\n');
    }
    let entry = json!({ "type": "custom-title", "customTitle": title, "sessionId": id });
    data.extend_from_slice(entry.to_string().as_bytes());
    data.push(b'\n');
    file.write_all(&data).and_then(|_| file.sync_data()).map_err(|e| e.to_string())
}

fn send(stdin: &mut impl Write, value: Value) -> Result<(), String> {
    writeln!(stdin, "{value}").and_then(|_| stdin.flush()).map_err(|e| e.to_string())
}

fn response(rx: &mpsc::Receiver<Result<Value, String>>, id: u64, deadline: Instant, operation: &str) -> Result<(), String> {
    loop {
        let timeout = deadline.saturating_duration_since(Instant::now());
        let value = rx.recv_timeout(timeout).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => format!("Codex {operation} timed out; reload the list before retrying"),
            mpsc::RecvTimeoutError::Disconnected => format!("Codex app-server closed before confirming {operation}"),
        })??;
        if value.get("id").and_then(Value::as_u64) != Some(id) || value.get("method").is_some() {
            continue;
        }
        if let Some(error) = value.get("error") {
            return Err(format!("Codex {operation}: {}", error.get("message").and_then(Value::as_str).unwrap_or("request failed")));
        }
        if value.get("result").is_some() {
            return Ok(());
        }
        return Err("invalid Codex app-server response".into());
    }
}

fn codex_request(program: &str, method: &str, params: Value) -> Result<(), String> {
    // Let Codex update all of its own indexes; writing SQLite directly is not enough.
    let spawn = |exe: &str| {
        Command::new(exe)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    };
    let operation = if method == "thread/archive" { "archive" } else { "rename" };
    let mut child = spawn(program)
        .or_else(|error| {
            if cfg!(windows) && error.kind() == ErrorKind::NotFound && Path::new(program).extension().is_none() {
                spawn(&format!("{program}.cmd"))
            } else {
                Err(error)
            }
        })
        .map_err(|e| format!("cannot start Codex app-server ({program}): {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(16);
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let value = line.map_err(|e| e.to_string()).and_then(|line| serde_json::from_str(&line).map_err(|e| e.to_string()));
            if tx.send(value).is_err() {
                break;
            }
        }
    });
    let result = (|| {
        let deadline = Instant::now() + Duration::from_secs(15);
        send(
            &mut stdin,
            json!({ "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "zj_sidebar", "version": env!("CARGO_PKG_VERSION") } } }),
        )?;
        response(&rx, 1, deadline, operation)?;
        send(&mut stdin, json!({ "method": "initialized", "params": {} }))?;
        send(&mut stdin, json!({ "id": 2, "method": method, "params": params }))?;
        response(&rx, 2, deadline, operation)
    })();
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_rename_appends_native_metadata_and_preserves_messages() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("zjsb-rename-test-{}-{nonce}", std::process::id()));
        let project = root.join("-project");
        fs::create_dir_all(&project).unwrap();
        let id = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
        let path = project.join(format!("{id}.jsonl"));
        let message = r#"{"type":"user","timestamp":"2026-11-24T10:00:00Z","message":{"content":"original prompt"}}"#;
        fs::write(&path, message).unwrap();
        let title = "排查支付：\"重试\" $(example)";
        rename_claude(&root, "/project", id, title).unwrap();
        rename_claude(&root, "/project", id, "Second title").unwrap();
        let data = fs::read_to_string(&path).unwrap();
        assert!(data.starts_with(message));
        let entries: Vec<Value> = data.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[1], json!({"type":"custom-title","customTitle":title,"sessionId":id}));
        assert_eq!(entries[2]["customTitle"], "Second title");
        assert!(rename_claude(&root, "/project", "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb", "Missing").is_err());
        assert_eq!(fs::read_dir(&project).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn codex_response_ignores_notifications_and_reports_rpc_errors() {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(json!({"method":"thread/name/updated"}))).unwrap();
        tx.send(Ok(json!({"id":2,"method":"server/request"}))).unwrap();
        tx.send(Ok(json!({"id":2,"error":{"message":"Thread not found"}}))).unwrap();
        assert_eq!(response(&rx, 2, Instant::now() + Duration::from_secs(1), "rename").unwrap_err(), "Codex rename: Thread not found");
    }

    #[test]
    fn codex_response_requires_matching_confirmation() {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(json!({"id":1,"result":{}}))).unwrap();
        drop(tx);
        assert!(response(&rx, 2, Instant::now() + Duration::from_secs(1), "rename").is_err());
    }
}
