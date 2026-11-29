use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

pub fn decode_title(hex: &str) -> Result<String, String> {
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
    let title = title.trim();
    if !crate::is_uuid(id) || title.is_empty() || title.chars().any(char::is_control) {
        return Err("expected a session UUID and a non-empty, single-line name".into());
    }
    match kind {
        "codex" => rename_codex(codex, id, title),
        "claude" => {
            let projects = crate::home_dir()
                .ok_or("no home directory")?
                .join(".claude/projects");
            rename_claude(&projects, id, cwd, title).map_err(|e| e.to_string())
        }
        _ => Err("unknown session type".into()),
    }
}

fn rename_claude(projects: &Path, id: &str, cwd: &str, title: &str) -> io::Result<()> {
    let key: String = cwd
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let filename = format!("{id}.jsonl");
    let mut found = None;
    let mut ambiguous = false;
    for entry in fs::read_dir(projects)? {
        let entry = entry?;
        let path = entry.path().join(&filename);
        if !path.is_file() {
            continue;
        }
        if entry.file_name() == key.as_str() {
            found = Some(path);
            ambiguous = false;
            break;
        }
        ambiguous |= found.is_some();
        found = Some(path);
    }
    if ambiguous {
        return Err(io::Error::other("multiple transcripts match this session"));
    }
    let path = found.ok_or_else(|| io::Error::other("Claude session not found"))?;
    // Same append-only record as Claude's renameSession(). Write the whole record
    // together so simultaneous renames don't interleave their fields.
    let record = json!({"type":"custom-title", "sessionId":id, "customTitle":title});
    let mut file = OpenOptions::new().append(true).read(true).open(path)?;
    let mut last = [b'\n'];
    if file.metadata()?.len() > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
    }
    let separator = if last == [b'\n'] { "" } else { "\n" };
    file.write_all(format!("{separator}{record}\n").as_bytes())
}

fn rename_codex(exe: &str, id: &str, title: &str) -> Result<(), String> {
    let spawn = |exe: &str| {
        Command::new(exe)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    };
    let mut child = spawn(exe)
        .or_else(|err| {
            if cfg!(windows)
                && err.kind() == io::ErrorKind::NotFound
                && Path::new(exe).extension().is_none()
            {
                spawn(&format!("{exe}.cmd"))
            } else {
                Err(err)
            }
        })
        .map_err(|e| format!("could not start {exe} app-server: {e}"))?;
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (send, recv) = mpsc::channel();
    let params = json!({"threadId":id, "name":title});
    std::thread::spawn(move || {
        let _ = send.send(rename_rpc(input, BufReader::new(output), params));
    });
    let result = recv.recv_timeout(Duration::from_secs(30));
    let _ = child.kill();
    let _ = child.wait();
    result
        .map_err(|e| format!("Codex rename: {e}"))?
        .map_err(|e| e.to_string())
}

fn rename_rpc(mut input: impl Write, mut output: impl BufRead, params: Value) -> io::Result<()> {
    let init = json!({"clientInfo":{"name":"zjsb-helper","version":env!("CARGO_PKG_VERSION")}});
    for (id, method, params) in [(1, "initialize", init), (2, "thread/name/set", params)] {
        if id == 2 {
            writeln!(input, "{}", json!({"method":"initialized"}))?;
        }
        writeln!(
            input,
            "{}",
            json!({"id":id,"method":method,"params":params})
        )?;
        input.flush()?;
        loop {
            let mut line = String::new();
            if output.read_line(&mut line)? == 0 {
                return Err(io::Error::other("Codex app-server closed before replying"));
            }
            let msg: Value = serde_json::from_str(&line)?;
            if msg["id"] != id || msg.get("method").is_some() {
                continue;
            }
            if msg.get("result").is_none() {
                return Err(io::Error::other(
                    msg["error"]["message"]
                        .as_str()
                        .unwrap_or("Codex request failed"),
                ));
            }
            break;
        }
    }
    Ok(())
}
