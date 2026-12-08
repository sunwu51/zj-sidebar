#!/usr/bin/env python3
"""Test native rename/archive compatibility using isolated fixtures."""

import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


helper = Path(sys.argv[1]).resolve()
session_id = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa"
title = '支付排查 "重试" $(must-stay-text) `literal`'

with tempfile.TemporaryDirectory(prefix="zjsb-session-rename-") as tmp:
    root = Path(tmp).resolve()
    project = root / "project"
    project.mkdir()
    fixture_home = root / "home"
    key = "".join(c if c.isascii() and c.isalnum() else "-" for c in str(project))
    claude_home = root / "custom claude home"
    storage = claude_home / "projects" / key
    storage.mkdir(parents=True)
    transcript = storage / f"{session_id}.jsonl"
    message = {"type": "user", "cwd": str(project), "timestamp": "2026-11-24T10:00:00Z", "message": {"content": "Original prompt"}}
    original = json.dumps(message, separators=(",", ":"))
    transcript.write_text(original)  # exercise a missing trailing newline
    env = dict(os.environ, HOME=str(fixture_home), USERPROFILE=str(fixture_home),
               CODEX_HOME=str(fixture_home / ".codex"), CLAUDE_CONFIG_DIR=str(claude_home))

    def cli(*args, ok=True):
        result = subprocess.run([str(helper), *map(str, args)], env=env, capture_output=True, text=True, timeout=20)
        assert (result.returncode == 0) == ok, result.stderr
        return result

    def run(kind, value, executable="codex", target=session_id, ok=True):
        return cli("rename", kind, project, target, value, executable, ok=ok)

    run("claude", title)
    entries = [json.loads(line) for line in transcript.read_text().splitlines()]
    assert entries == [message, {"type": "custom-title", "customTitle": title, "sessionId": session_id}]
    run("claude", "Updated again")
    rows = subprocess.check_output([str(helper), "recent", "100"], env=env, text=True)
    row = json.loads(rows.strip())
    assert row["id"] == session_id and row["title"] == "Updated again", row
    assert row["updated_ms"] == 1795514400000, row  # original message time, not rename time
    before = transcript.read_bytes()
    for invalid in ["", "   ", "line\nbreak", "tab\ttitle", "escape\x1btitle"]:
        run("claude", invalid, ok=False)
    run("claude", "Missing", target="bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb", ok=False)
    run("claude", "Invalid ID", target="../../escape", ok=False)
    assert transcript.read_bytes() == before
    assert list(storage.iterdir()) == [transcript]
    print("ok  Claude native title persistence, activity time and validation")

    # Zellij v0.7.2 reverses cwd/id and can transport a UTF-8 title as hex.
    cli("rename", "claude", session_id, project, "Upstream argument order", "codex")
    assert json.loads(cli("recent", 100, project).stdout)["title"] == "Upstream argument order"
    cli("rename-encoded", "claude", session_id, project, title.encode().hex(), "codex")
    assert json.loads(cli("recent", 100, project).stdout)["title"] == title
    before = transcript.read_bytes()
    for encoded in ["a", "zz", "ff", "0a"]:
        cli("rename-encoded", "claude", session_id, project, encoded, "codex", ok=False)
    cli("rename", "claude", session_id, session_id, "Ambiguous", "codex", ok=False)
    cli("archive", "claude", session_id, project, "codex")
    cli("archive", "claude", session_id, project, "codex")
    assert (storage / ".zjsb-hidden" / session_id).is_file()
    assert cli("recent", 100).stdout == cli("recent", 100, project).stdout == ""
    assert transcript.read_bytes() == before
    assert not (fixture_home / ".claude").exists()
    print("ok  both rename orders, Unicode hex titles and non-destructive Claude hiding")

    # A fake native Codex checks the exact protocol; it never starts an agent turn.
    program = root / "fake codex"
    log = root / "requests.jsonl"
    program.write_text(f"#!{sys.executable}\n" + '''import json, pathlib, sys
log = pathlib.Path(__file__).with_name("requests.jsonl")
for line in sys.stdin:
    request = json.loads(line)
    with log.open("a") as out:
        out.write(json.dumps(request) + "\\n")
    method = request["method"]
    if method == "initialize":
        print(json.dumps({"id": request["id"], "result": {}}), flush=True)
    elif method == "initialized":
        continue
    elif method in ("thread/name/set", "thread/archive"):
        print(json.dumps({"method": "thread/name/updated", "params": {}}), flush=True)
        if request["params"].get("name") == "fail":
            reply = {"error": {"message": "Thread not found"}}
        else:
            reply = {"result": {}}
        print(json.dumps({"id": request["id"], **reply}), flush=True)
    else:
        raise RuntimeError("Unexpected method: " + method)
''')
    program.chmod(0o755)
    run("codex", title, program)
    requests = [json.loads(line) for line in log.read_text().splitlines()]
    assert [r["method"] for r in requests] == ["initialize", "initialized", "thread/name/set"]
    assert requests[-1]["params"] == {"threadId": session_id, "name": title}
    assert "Thread not found" in run("codex", "fail", program, ok=False).stderr
    run("codex", title, root / "missing executable", ok=False)
    cli("archive", "codex", session_id, project, program)
    request = json.loads(log.read_text().splitlines()[-1])
    assert request["method"] == "thread/archive" and request["params"] == {"threadId": session_id}, request
    print("ok  Codex handshake, native rename/archive requests and failure propagation")

    # The native index must override a stale legacy SQLite name after a reload.
    codex_home = fixture_home / ".codex"
    codex_home.mkdir(parents=True)
    with sqlite3.connect(codex_home / "state_1.sqlite") as conn:
        conn.execute("CREATE TABLE threads (id TEXT, cwd TEXT, source TEXT, name TEXT, title TEXT, first_user_message TEXT, updated_at INTEGER, updated_at_ms INTEGER, archived INTEGER)")
        conn.execute("INSERT INTO threads VALUES (?, ?, 'cli', 'Stale name', 'Old title', 'First prompt', 1, 1000, 0)", (session_id, str(project)))
    index = codex_home / "session_index.jsonl"
    index.write_text(json.dumps({"id": session_id, "thread_name": "Previous name"}) + "\n" + json.dumps({"id": session_id, "thread_name": title}) + '\n{"partial":')
    rows = subprocess.check_output([str(helper), "codex", str(project)], env=env, text=True)
    assert json.loads(rows.strip())["title"] == title
    (codex_home / "state_1.sqlite").unlink()
    index.unlink()
    print("ok  latest Codex name index overrides stale SQLite names and ignores partial records")

    if len(sys.argv) > 2:
        # Optional real Codex test, still entirely inside the temporary home.
        native = Path(sys.argv[2]).resolve()
        sessions = codex_home / "sessions/2026/11/24"
        sessions.mkdir(parents=True)
        rollout = sessions / f"rollout-2026-11-24T10-00-00-{session_id}.jsonl"
        records = [
            {"timestamp": "2026-11-24T10:00:00Z", "type": "session_meta", "payload": {"id": session_id, "timestamp": "2026-11-24T10:00:00Z", "cwd": str(project), "originator": "codex_cli_rs", "cli_version": "0.1.0", "source": "cli", "model_provider": "openai"}},
            {"timestamp": "2026-11-24T10:00:01Z", "type": "event_msg", "payload": {"type": "user_message", "message": "Fixture prompt", "images": [], "local_images": [], "text_elements": []}},
        ]
        rollout.write_text("".join(json.dumps(r) + "\n" for r in records))
        run("codex", "First native name", native)
        db = max(codex_home.glob("state_*.sqlite"), key=lambda p: int(p.stem.split("_")[1]))
        with sqlite3.connect(db) as conn:
            conn.execute("UPDATE threads SET name = ? WHERE id = ?", ("Stale legacy name", session_id))
        run("codex", title, native)
        rows = subprocess.check_output([str(helper), "codex", str(project)], env=env, text=True)
        matches = [row for row in map(json.loads, rows.splitlines()) if row["id"] == session_id]
        with sqlite3.connect(db) as conn:
            stored = conn.execute("SELECT id, cwd, source, name, title, archived FROM threads").fetchall()
        assert matches, (rows, stored)
        entry = matches[0]
        assert entry["title"] == title, entry
        print("ok  real Codex native rename survives reloading with a stale SQLite name")
        cli("archive", "codex", session_id, project, native)
        assert not rollout.exists()
        assert list((codex_home / "archived_sessions").glob(f"*{session_id}.jsonl"))
        assert cli("codex", project).stdout == ""
        print("ok  real Codex archive moves the isolated rollout and removes it from the picker")
