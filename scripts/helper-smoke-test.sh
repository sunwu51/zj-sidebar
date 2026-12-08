#!/usr/bin/env bash
# Smoke test for zjsb-helper on Linux/macOS: builds a fake $HOME with a Codex thread
# database and fake `claude`/`codex` processes, then checks what the helper reports.
#   usage: scripts/helper-smoke-test.sh /path/to/zjsb-helper
set -euo pipefail

HELPER=${1:?usage: helper-smoke-test.sh /path/to/zjsb-helper}
T=$(mktemp -d)
cleanup() {
  kill $(jobs -p) 2>/dev/null || true
  pkill -f "$T/bin/" 2>/dev/null || true
  rm -rf "$T"
}
trap cleanup EXIT

export HOME="$T/home"
unset CODEX_HOME USERPROFILE
export CLAUDE_CONFIG_DIR="$T/custom-claude"
mkdir -p "$HOME/.codex" "$CLAUDE_CONFIG_DIR/sessions" "$T/bin" "$T/proj/Alpha" "$T/proj/alpha-other"

# ---- codex: thread list -------------------------------------------------------------
python3 - "$HOME/.codex/state_5.sqlite" "$T/proj/Alpha" "$T/proj/alpha-other" <<'PY'
import sqlite3, sys
db, cwd, other = sys.argv[1:4]
c = sqlite3.connect(db)
c.execute("""CREATE TABLE threads (id TEXT PRIMARY KEY, cwd TEXT, source TEXT, name TEXT, title TEXT,
             first_user_message TEXT, updated_at INTEGER, updated_at_ms INTEGER, archived INTEGER)""")
c.executemany("INSERT INTO threads VALUES (?,?,?,?,?,?,?,?,?)", [
    ("1" * 8 + "-1111-1111-1111-" + "1" * 12, cwd, "cli", "Named thread", "t", "m", 100, 100000, 0),
    ("2" * 8 + "-2222-2222-2222-" + "2" * 12, cwd, "vscode", None, "", "First message\nsecond line", 200, None, 0),
    ("3" * 8 + "-3333-3333-3333-" + "3" * 12, cwd, "cli", "Archived", "t", "m", 400, 400000, 1),
    ("4" * 8 + "-4444-4444-4444-" + "4" * 12, cwd, "exec", "Non-interactive", "t", "m", 500, 500000, 0),
    ("5" * 8 + "-5555-5555-5555-" + "5" * 12, other, "cli", "Other directory", "t", "m", 600, 600000, 0),
    ("6" * 8 + "-6666-6666-6666-" + "6" * 12, cwd + "/", "cli", "Trailing slash", "t", "m", 300, 300000, 0),
    ("00000000-0000-0000-0000-000000000000", cwd, "cli", "", "", "", 700, 700000, 0),
])
c.commit()
PY

out=$("$HELPER" codex "$T/proj/Alpha")
python3 - "$out" <<'PY'
import json, sys
rows = [json.loads(l) for l in sys.argv[1].splitlines()]
got = [(r["id"][0], r["title"], r["updated_ms"]) for r in rows]
want = [("6", "Trailing slash", 300000), ("2", "First message", 200000), ("1", "Named thread", 100000)]
assert got == want, f"codex threads:\n  got  {got}\n  want {want}"
PY
echo "ok  codex thread list"

# Use two Claude directories (one with a normalized key collision) and a newer
# Codex thread in another directory. Scope must be applied before the limit.
python3 - "$CLAUDE_CONFIG_DIR/projects" "$T/proj/Alpha" "$T/proj/alpha-other" <<'PY'
import json, pathlib, re, sys
projects, cwd, other = sys.argv[1:]
for directory, timestamp, title, digit in (
    (cwd, "2026-01-01T01:00:00Z", "Claude for Alpha", "7"),
    (other, "2026-01-01T03:00:00Z", "Claude for other project", "8"),
    (other.replace("alpha-other", "alpha_other"), "2026-01-01T04:00:00Z", "Similar project key", "9"),
):
    folder = pathlib.Path(projects, re.sub(r"[^a-zA-Z0-9]", "-", directory))
    folder.mkdir(parents=True, exist_ok=True)
    record = {"type": "user", "cwd": directory, "timestamp": timestamp, "message": {"content": title}}
    (folder / f"{digit * 8}-{digit * 4}-{digit * 4}-{digit * 4}-{digit * 12}.jsonl").write_text(
        json.dumps(record, separators=(",", ":")) + "\n"
    )
PY
out=$("$HELPER" recent 2 "$T/proj/Alpha/")
collision=$("$HELPER" recent 1 "$T/proj/alpha-other")
python3 - "$out" "$collision" <<'PY'
import json, sys
scoped = [json.loads(line) for line in sys.argv[1].splitlines()]
assert [(r["kind"], r["title"]) for r in scoped] == [
    ("claude", "Claude for Alpha"), ("codex", "Trailing slash")
], scoped
assert json.loads(sys.argv[2])["title"] == "Claude for other project"
PY
echo "ok  session history filtered before limit"

# ---- running sessions ------------------------------------------------------------------
# a fake agent shows up as a process named like the agent, with the agent's arguments
cat > "$T/bin/codex" <<'EOF'
#!/usr/bin/env python3
import time
time.sleep(120)
EOF
cp "$T/bin/codex" "$T/bin/interpreter-child"
chmod +x "$T/bin/codex" "$T/bin/interpreter-child"

A=aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa
B=bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb
C=cccccccc-cccc-cccc-cccc-cccccccccccc

# pane 1: a shell running `codex resume <A>`
bash -c "'$T/bin/codex' resume $A & wait" &
SH1=$!
# pane 2: an interpreter process with no agent keyword; only the native PID record identifies it.
bash -c "'$T/bin/interpreter-child' & echo \$! > '$T/claude.pid'; wait" &
SH2=$!
# pane 3: the pane's own process is the agent
"$T/bin/codex" resume $C &
SH3=$!
sleep 1.5

CPID=$(cat "$T/claude.pid")
python3 - "$CLAUDE_CONFIG_DIR/sessions/$CPID.json" "$B" "$T/proj/Alpha" <<'PY'
import json, pathlib, sys
pathlib.Path(sys.argv[1]).write_text(json.dumps({"sessionId": sys.argv[2], "cwd": sys.argv[3]}))
PY

out=$("$HELPER" running "$SH1" "$SH2" "$SH3" 999999)
panes="[{\"root\":$SH1,\"title\":\"\"},{\"root\":$SH2,\"title\":\"\"},{\"root\":$SH3,\"title\":\"\"}]"
rich=$("$HELPER" running-panes "$panes")
python3 - "$out" "$SH1" "$SH2" "$SH3" "$A" "$B" "$C" "$rich" "$CPID" "$T/proj/Alpha" <<'PY'
import json, sys
sh1, sh2, sh3 = map(int, sys.argv[2:5])
a, b, c = sys.argv[5:8]
want = {(sh1, "codex", a), (sh2, "claude", b), (sh3, "codex", c)}
for out in [sys.argv[1], sys.argv[8]]:
    records = [json.loads(line) for line in out.splitlines()]
    rows = {(r["root"], r["kind"], r["id"]) for r in records}
    assert rows == want, (rows, want)
    native = next(r for r in records if r["root"] == sh2)
    assert (native["pid"], native["depth"], native["source"], native["cwd"]) == (
        int(sys.argv[9]), 1, "native", sys.argv[10]
    ), native
    direct = next(r for r in records if r["root"] == sh3)
    assert (direct["pid"], direct["depth"], direct["source"]) == (sh3, 0, "argv"), direct
PY
echo "ok  running and running-panes use native Claude PID records on Unix and argv fallbacks"
echo "all good"
