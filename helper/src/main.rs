//! Native companion for the zj-sidebar plugin, for data a wasm plugin can't read.
//!
//! `zjsb-helper codex <cwd>` prints one JSON object per line
//! (`{"id","title","updated_ms"}`) for the Codex threads `codex resume` would list
//! for that directory, newest first.
//!
//! `zjsb-helper size|highlight ...` tells the diff overlay how big the two versions of a file
//! are and how to color them (see `highlight.rs`).
//!
//! `zjsb-helper recent <n> [cwd]` prints the `n` newest Claude Code and Codex sessions,
//! optionally for one directory (`{"kind","id","title","cwd","updated_ms"}`).
//!
//! `rename` and `rename-encoded` persist native session names without starting a turn.
//! `archive` archives Codex threads or hides Claude sessions from this helper’s lists.
//!
//! `running <pid>...` and `running-panes <json>` report sessions under the given
//! pane roots, using native records, optional tracking hooks, and argv fallbacks.

mod claude_view;
mod git_actions;
mod git_views;
mod highlight;
mod procs;
mod recent;
mod rename;
mod tracking;

use std::collections::{BTreeSet, HashMap};
use std::env;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde_json::json;

/// Sources `codex resume` shows without `--include-non-interactive`.
const INTERACTIVE_SOURCES: &[&str] = &["cli", "vscode"];

fn codex_home() -> Option<PathBuf> {
    if let Some(h) = env::var_os("CODEX_HOME") {
        return Some(PathBuf::from(h));
    }
    Some(home_dir()?.join(".codex"))
}

/// The newest `state_<n>.sqlite` (the number is a schema version).
fn state_db(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let n: u32 = name.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse().ok()?;
            Some((n, e.path()))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

/// Compare paths for equality. Windows paths (`C:\..`, optionally with a `\\?\` prefix)
/// are case-insensitive with unified separators; others are compared as is.
fn norm(path: &str) -> String {
    let p = path.strip_prefix(r"\\?\").unwrap_or(path);
    if p.as_bytes().get(1) == Some(&b':') || p.starts_with(r"\\") {
        let mut p = p.replace('/', "\\").to_lowercase();
        while p.len() > 3 && p.ends_with('\\') {
            p.pop();
        }
        p
    } else {
        let t = p.trim_end_matches('/');
        if t.is_empty() { "/".to_string() } else { t.to_string() }
    }
}

fn first_line(s: &str) -> &str {
    s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}

/// Codex's native rename index is append-only: the last valid name wins.
/// Some versions update SQLite's `title` while an older `name` remains populated.
fn thread_names(home: &Path) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let Ok(file) = std::fs::File::open(home.join("session_index.jsonl")) else { return names };
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if let (Some(id), Some(name)) = (value["id"].as_str(), value["thread_name"].as_str()) {
            if !first_line(name).is_empty() {
                names.insert(id.to_string(), name.to_string());
            }
        }
    }
    names
}

/// A Codex thread as `codex resume` would list it.
pub struct Thread {
    pub id: String,
    pub cwd: String,
    pub title: String,
    pub updated_ms: i64,
}

/// The interactive threads (newest first), of one directory or of all of them.
pub fn codex_threads(cwd: Option<&str>) -> Result<Vec<Thread>, String> {
    let home = codex_home().ok_or("no home directory")?;
    let db = state_db(&home).ok_or("no codex state database")?;
    let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|e| e.to_string())?;
    conn.busy_timeout(Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, cwd, source, COALESCE(name, ''), title, first_user_message,
                    COALESCE(updated_at_ms, updated_at * 1000)
             FROM threads
             WHERE archived = 0
             ORDER BY 7 DESC",
        )
        .map_err(|e| e.to_string())?;
    let want = cwd.map(norm);
    let names = thread_names(&home);
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows.flatten() {
        let (id, thread_cwd, source, name, title, first_msg, updated_ms) = row;
        if !INTERACTIVE_SOURCES.contains(&source.as_str()) || want.as_ref().is_some_and(|w| norm(&thread_cwd) != *w) {
            continue;
        }
        let Some(title) = [names.get(&id).map(String::as_str).unwrap_or(""), &name, &title, &first_msg]
            .into_iter()
            .map(|s| first_line(s))
            .find(|s| !s.is_empty())
        else {
            continue; // Codex can persist a shell of a thread before the first message.
        };
        out.push(Thread { id, cwd: thread_cwd, title: title.to_string(), updated_ms });
    }
    Ok(out)
}

fn codex(cwd: &str) -> Result<(), String> {
    for t in codex_threads(Some(cwd))? {
        println!("{}", json!({ "id": t.id, "title": t.title, "updated_ms": t.updated_ms }));
    }
    Ok(())
}

pub fn home_dir() -> Option<PathBuf> {
    env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")).map(PathBuf::from)
}

fn claude_home() -> Option<PathBuf> {
    env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".claude")))
}

fn claude_projects() -> Option<PathBuf> {
    Some(claude_home()?.join("projects"))
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, c)| {
        if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() }
    })
}

// The Herdr development helper originally took cwd before id. Zellij v0.7.2
// passes the id first. Keep both wire formats (including remote Herdr callers).
fn rename_args<'a>(first: &'a str, second: &'a str) -> Result<(&'a str, &'a str), String> {
    match (is_uuid(first), is_uuid(second)) {
        (true, false) => Ok((first, second)),
        (false, true) => Ok((second, first)),
        _ => Err("rename requires one session UUID and one working directory".into()),
    }
}

/// The session id in a command line like `claude --resume <id>` / `codex resume <id>`.
fn session_from_cmdline(cmdline: &str) -> Option<(&'static str, String)> {
    let tokens: Vec<String> = cmdline.split_whitespace().map(|t| t.trim_matches('"').to_string()).collect();
    let lower = cmdline.to_lowercase();
    let after = |flags: &[&str]| {
        tokens.windows(2).find(|w| flags.contains(&w[0].as_str()) && is_uuid(&w[1])).map(|w| w[1].clone())
    };
    if lower.contains("codex") {
        if let Some(id) = after(&["resume"]) {
            return Some(("codex", id));
        }
    }
    if lower.contains("claude") {
        if let Some(id) = after(&["--resume", "-r", "--session-id"]) {
            return Some(("claude", id));
        }
    }
    None
}

/// Claude Code records each running process in `~/.claude/sessions/<pid>.json`.
fn claude_session_of(pid: u32) -> Option<serde_json::Value> {
    let path = claude_home()?.join("sessions").join(format!("{pid}.json"));
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some(json!({"kind":"claude", "id":v.get("sessionId")?.as_str()?,
        "cwd":v.get("cwd").and_then(serde_json::Value::as_str), "source":"native"}))
}

fn running(roots: &[u32], titles: &HashMap<u32, String>) -> Result<(), String> {
    let all = procs::list();
    if all.is_empty() { return Err("process snapshot unavailable; keeping last known state".into()); }
    let live = tracking::live(&all);
    let native: HashMap<_, _> = all.iter()
        // Unix launchers can appear under an interpreter name (eg. python3).
        // The per-PID native record is authoritative there; don't discard it
        // based on the executable name.
        .filter(|p| !cfg!(windows) || ["claude", "node", "bun"].iter().any(|n| p.exe.contains(n)))
        .filter_map(|p| claude_session_of(p.pid).map(|v| (p.pid, v))).collect();
    let mut codex_dirs = None;
    let mut claude_dirs = HashMap::new();
    let mut children: HashMap<u32, Vec<&procs::Proc>> = HashMap::new();
    for p in &all {
        if p.pid != p.ppid {
            children.entry(p.ppid).or_default().push(p);
        }
    }
    let by_pid: HashMap<u32, &procs::Proc> = all.iter().map(|p| (p.pid, p)).collect();
    let mut seen = BTreeSet::new();
    let mut inventory = None;
    let mut inventory_requested = false;
    let live_pids: Vec<_> = all.iter().filter(|p| p.exe.contains("claude")).map(|p| p.pid).collect();
    for &root in roots {
        let mut records = Vec::new();
        let mut has_claude = false;
        // the pane's own process counts too (a pane started directly as `claude`)
        let mut stack = vec![(root, 0u32)];
        let mut visited = BTreeSet::new();
        while let Some((pid, depth)) = stack.pop() {
            if !visited.insert(pid) {
                continue;
            }
            stack.extend(children.get(&pid).into_iter().flatten().map(|c| (c.pid, depth + 1)));
            let Some(p) = by_pid.get(&pid) else { continue };
            has_claude |= p.exe.contains("claude");
            // Reading a command line costs a syscall per process on Windows, so skip
            // processes that can't be an agent; on Unix the listing has them already.
            if cfg!(windows) && !["claude", "codex", "node", "bun"].iter().any(|n| p.exe.contains(n)) {
                continue;
            }
            let found = live.get(&pid).cloned().or_else(|| native.get(&pid).cloned())
                .or_else(|| {
                    // npm wrappers keep their original argv after an in-app resume.
                    // A live hook from their actual child agent supersedes that argv.
                    if live.keys().chain(native.keys()).any(|child| {
                        let mut ancestor = *child;
                        let mut checked = BTreeSet::new();
                        while checked.insert(ancestor) {
                            let Some(p) = by_pid.get(&ancestor) else { break };
                            if p.ppid == pid { return true; }
                            ancestor = p.ppid;
                        }
                        false
                    }) { return None; }
                    let cmdline = procs::cmdline(p)?;
                    let (kind, id) = session_from_cmdline(&cmdline)?;
                    let cwd = if kind == "codex" {
                        let dirs = codex_dirs.get_or_insert_with(|| codex_threads(None).unwrap_or_default()
                            .into_iter().map(|t| (t.id, t.cwd)).collect::<HashMap<_, _>>());
                        dirs.get(&id).cloned()
                    } else {
                        claude_dirs.entry(id.clone()).or_insert_with(|| recent::claude_cwd(&id)).clone()
                    };
                    Some(json!({"kind":kind,"id":id,"cwd":cwd,"source":"argv"}))
                });
            if let Some(mut value) = found {
                let kind = value["kind"].as_str().unwrap_or_default().to_string();
                has_claude |= kind == "claude";
                let id = value["id"].as_str().unwrap_or_default().to_string();
                if seen.insert((root, kind, id)) {
                    value["root"] = json!(root);
                    value["pid"] = json!(pid);
                    value["depth"] = json!(depth);
                    records.push(value);
                }
            }
        }
        if has_claude && let Some(title) = titles.get(&root) {
            if !inventory_requested {
                inventory = claude_view::inventory();
                inventory_requested = true;
            }
            if let Some(mut resolved) = inventory.as_ref().and_then(|list| claude_view::resolve(title, list, &live_pids)) {
                resolved["root"] = json!(root);
                records = vec![resolved];
            }
        }
        for value in records { println!("{value}"); }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, kind] if cmd == "tracking-hook" => { tracking::hook(kind); Ok(()) }
        [cmd, action] if cmd == "tracking" => tracking::cli(action, None),
        [cmd, action, kind] if cmd == "tracking" => tracking::cli(action, Some(kind)),
        [cmd, cwd] if cmd == "codex" => codex(cwd),
        [cmd, n] if cmd == "recent" => recent::recent(n.parse().unwrap_or(50), None),
        [cmd, n, cwd] if cmd == "recent" => recent::recent(n.parse().unwrap_or(50), Some(cwd)),
        [cmd, kind, first, second, title, codex] if cmd == "rename" => {
            rename_args(first, second).and_then(|(id, cwd)| rename::rename(kind, id, cwd, title, codex))
        }
        [cmd, kind, id, cwd, title, codex] if cmd == "rename-encoded" => {
            rename::decode_title(title).and_then(|title| rename::rename(kind, id, cwd, &title, codex))
        }
        [cmd, kind, id, cwd, codex] if cmd == "archive" => rename::archive(kind, id, cwd, codex),
        [cmd, panes] if cmd == "running-panes" => {
            match serde_json::from_str::<Vec<serde_json::Value>>(panes) {
                Ok(panes) => {
                    let titles: HashMap<_, _> = panes.iter().filter_map(|p| Some((
                        u32::try_from(p["root"].as_u64()?).ok()?, p["title"].as_str()?.to_string()))).collect();
                    running(&titles.keys().copied().collect::<Vec<_>>(), &titles)
                }
                Err(e) => Err(format!("invalid pane snapshot: {e}")),
            }
        }
        [cmd, pids @ ..] if cmd == "running" => running(&pids.iter().filter_map(|p| p.parse().ok()).collect::<Vec<_>>(), &HashMap::new()),
        [cmd, cwd, old, new] if cmd == "size" => highlight::size(cwd, old, new),
        [cmd, cwd, path, old, new] if cmd == "highlight" => highlight::highlight(cwd, path, old, new),
        [cmd, cwd, limit] if cmd == "git-log" => git_views::log(cwd, limit, "", "", None),
        [cmd, cwd, limit, scope, search] if cmd == "git-log" => git_views::log(cwd, limit, scope, search, None),
        [cmd, cwd, limit, scope, search, path] if cmd == "git-log" => git_views::log(cwd, limit, scope, search, Some(path)),
        [cmd, cwd] if cmd == "git-branches" => git_views::branches(cwd),
        [cmd, cwd, sha] if cmd == "git-commit" => git_views::commit(cwd, sha),
        [cmd, cwd, sha] if cmd == "git-compare-local" => git_views::compare_local(cwd, sha),
        [cmd, cwd] if cmd == "git-action-state" => git_actions::state(cwd),
        [cmd, cwd, request] if cmd == "git-mutate" => git_actions::mutate(cwd, request),
        [cmd, cwd, files] if cmd == "git-worktree-stats" => git_views::worktree_stats(cwd, files),
        [cmd, cwd, path] if cmd == "git-diff" => git_views::diff(cwd, path, None, false),
        [cmd, cwd, path, sha] if cmd == "git-diff" => git_views::diff(cwd, path, Some(sha), false),
        [cmd, cwd, path, sha, mode] if cmd == "git-diff" && mode == "--local" => git_views::diff(cwd, path, Some(sha), true),
        _ => Err("usage: zjsb-helper codex <cwd> | recent <n> [cwd] | rename <kind> <id> <cwd> <title> <codex-executable> | rename-encoded <kind> <id> <cwd> <hex-title> <codex-executable> | archive <kind> <id> <cwd> <codex-executable> | tracking status | tracking <install|repair|uninstall> <kind> | running <pid>... | running-panes <json> | size <cwd> <old> <new> | highlight <cwd> <path> <old> <new> | git-log <cwd> <limit> [scope query [path]] | git-branches <cwd> | git-commit <cwd> <sha> | git-compare-local <cwd> <sha> | git-action-state <cwd> | git-mutate <cwd> <json> | git-worktree-stats <cwd> <json> | git-diff <cwd> <path> [sha [--local]]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("zjsb-helper: {e}");
            ExitCode::FAILURE
        }
    }
}
