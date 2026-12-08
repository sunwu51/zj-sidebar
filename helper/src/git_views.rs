//! Read-only Git data for Herdr. Share the Zellij graph and diff algorithms.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Component, Path};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use unicode_width::UnicodeWidthStr;

#[allow(dead_code)]
#[path = "../../src/diffparse.rs"]
mod diffparse;
#[allow(dead_code)]
#[path = "../../src/gitlog.rs"]
mod gitlog;

const LIMIT: usize = 2 * 1024 * 1024;
const OUTPUT_LIMIT: &str = "Git output exceeds 2 MiB";
const JSON_LIMIT: usize = 7 * 1024 * 1024;
const FULL: &str = "--unified=99999999";
const CHANGES: &str = "--unified=3";

pub(crate) fn git(cwd: &str, args: &[&str], allow_changes: bool) -> Result<String, String> {
    git_output(cwd, args, allow_changes, true)
}

fn git_output(cwd: &str, args: &[&str], allow_changes: bool, literal: bool) -> Result<String, String> {
    let mut child = Command::new("git")
        .args(["--no-pager", "--no-optional-locks", if literal { "--literal-pathspecs" } else { "--no-literal-pathspecs" },
            "-c", "core.fsmonitor=false", "-c", "diff.autoRefreshIndex=false"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start Git: {e}"))?;
    let stderr = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut data = Vec::new();
        let _ = stderr.take(32768).read_to_end(&mut data);
        data
    });
    let mut data = Vec::new();
    let read = child.stdout.take().unwrap().take((LIMIT + 1) as u64).read_to_end(&mut data);
    if read.is_err() || data.len() > LIMIT {
        let _ = child.kill();
    }
    let status = child.wait();
    let errors = errors.join().unwrap_or_default();
    read.map_err(|e| e.to_string())?;
    if data.len() > LIMIT {
        return Err(OUTPUT_LIMIT.into());
    }
    let status = status.map_err(|e| e.to_string())?;
    if status.success() || (allow_changes && status.code() == Some(1)) {
        return Ok(String::from_utf8_lossy(&data).into_owned());
    }
    let error = String::from_utf8_lossy(&errors);
    let error = error.trim();
    Err(if error.is_empty() { format!("Git exited with {status}") } else { error.to_owned() })
}

pub(crate) fn root(cwd: &str) -> Result<String, String> {
    git(cwd, &["rev-parse", "--show-toplevel"], false).map(|s| s.trim_end_matches('\n').to_owned())
}

pub(crate) fn publish(value: Value) -> Result<(), String> {
    println!("{value}");
    Ok(())
}

fn graph_cells(cells: &[gitlog::Cell]) -> Vec<gitlog::Cell> {
    let mut rendered: Vec<_> = cells.iter().copied().take(24).collect();
    if cells.len() > 24 {
        rendered.push(('…', 0));
    }
    rendered
}

pub(crate) fn resolve(cwd: &str, reference: &str) -> Result<String, String> {
    let rev = format!("{reference}^{{commit}}");
    let sha = git(cwd, &["rev-parse", "--verify", "--end-of-options", &rev], false)?;
    let sha = sha.trim();
    if valid_hash(sha) { Ok(sha.to_owned()) } else { Err("invalid Git revision".into()) }
}

pub fn branches(cwd: &str) -> Result<(), String> {
    let cwd = root(cwd)?;
    let remotes = remotes(&cwd)?;
    let output = git(&cwd, &["for-each-ref", "--sort=-committerdate", "--count=4000",
        "--format=%(refname)%09%(HEAD)%09%(symref)%09%(upstream)", "refs/heads", "refs/remotes"], false)?;
    let mut current = None;
    let items: Vec<Value> = output.lines().filter_map(|row| {
        let mut fields = row.splitn(4, '\t');
        let id = fields.next()?;
        let head = fields.next()? == "*";
        if !fields.next()?.is_empty() { return None; } // e.g. origin/HEAD
        let (name, remote) = id.strip_prefix("refs/heads/").map(|n| (n, false))
            .or_else(|| id.strip_prefix("refs/remotes/").map(|n| (n, true)))?;
        let local_name = if remote { remote_local_name(id, &remotes)? } else { name };
        let upstream = fields.next().filter(|v| !v.is_empty());
        if head { current = Some(name.to_owned()); }
        Some(json!({ "id": id, "name": name, "localName": local_name, "upstream": upstream,
            "remote": remote, "current": head }))
    }).collect();
    publish(json!({"current": current, "items": items}))
}

pub(crate) fn remotes(cwd: &str) -> Result<Vec<String>, String> {
    git(cwd, &["remote"], false).map(|out| out.lines().map(str::to_owned).collect())
}

pub(crate) fn remote_local_name<'a>(reference: &'a str, remotes: &[String]) -> Option<&'a str> {
    gitlog::split_remote(reference.strip_prefix("refs/remotes/")?, remotes)
        .map(|(_, name)| name)
}

pub fn log(cwd: &str, requested: &str, scope: &str, search: &str, path: Option<&str>) -> Result<(), String> {
    let cwd = root(cwd)?;
    let count = requested.parse::<usize>().unwrap_or(200).clamp(1, 1000);
    let limit = format!("--max-count={}", count + 1);
    let filters = gitlog::Query::parse(search);
    let scope = filters.branch.as_deref().unwrap_or(scope);
    let scope_sha = if scope.is_empty() {
        None
    } else {
        match resolve(&cwd, scope) {
            Ok(sha) => Some(sha),
            Err(_) if scope == "HEAD" => return publish(json!({"root": cwd, "entries": [], "more": false})),
            Err(_) => return Err(format!("Unknown branch or ref: {scope}")),
        }
    };
    let hash = if let Some(prefix) = &filters.hash {
        let found = (4..=64).contains(&prefix.len()) && prefix.bytes().all(|b| b.is_ascii_hexdigit());
        let sha = found.then(|| resolve(&cwd, prefix).ok()).flatten();
        let Some(sha) = sha else {
            return publish(json!({"root": cwd, "entries": [], "more": false}));
        };
        if let Some(tip) = &scope_sha {
            if git(&cwd, &["merge-base", tip, &sha], false).ok().as_deref().map(str::trim) != Some(sha.as_str()) {
                return publish(json!({"root": cwd, "entries": [], "more": false}));
            }
        }
        Some(sha)
    } else {
        None
    };
    // Don't fetch large commit bodies until one is selected.
    let format = gitlog::LOG_FORMAT.trim_end_matches("%b");
    let mut args = vec!["log", "--date-order", &limit, "--no-show-signature", "--no-notes",
        "--no-color", "--regexp-ignore-case", "--fixed-strings", gitlog::LOG_DATE, format];
    let pathspec = match path {
        Some(path) if !valid_path(path) => return Err("invalid repository path".into()),
        Some(_) if filters.file.is_some() => return Err("This history already has a file scope; remove the file: filter".into()),
        Some(path) => Some(format!(":(top,literal){path}")),
        None => filters.pathspec(),
    };
    let author = filters.author.map(|value| format!("--author={value}"));
    let msg = filters.msg.map(|value| format!("--grep={value}"));
    args.extend(author.as_deref());
    args.extend(msg.as_deref());
    if let Some(sha) = &hash {
        args.extend(["--no-walk", sha]);
    } else if let Some(sha) = &scope_sha {
        args.push(sha);
    } else {
        args.push("--all");
    }
    args.push("--");
    args.extend(pathspec.as_deref());
    let output = git_output(&cwd, &args, false, false)?;
    let mut commits = gitlog::parse_log(&output);
    let more = commits.len() > count;
    commits.truncate(count);
    let graph = gitlog::graph(&commits);
    let entries: Vec<Value> = commits.into_iter().zip(graph).map(|(c, g)| json!({
        "sha": c.sha, "short": c.short(), "author": c.author, "date": c.date,
        "refs": c.decorations, "subject": c.subject, "node": graph_cells(&g.node), "link": graph_cells(&g.link),
    })).collect();
    publish(json!({"root": cwd, "entries": entries, "more": more, "scope": scope,
        "filtered": author.is_some() || msg.is_some() || pathspec.is_some() || hash.is_some()}))
}

pub(crate) fn valid_hash(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|c| c.is_ascii_hexdigit())
}

fn empty_tree(cwd: &str) -> Result<String, String> {
    git(cwd, &["hash-object", "-t", "tree", "--stdin"], false).map(|s| s.trim().into())
}

fn commit_metadata(cwd: &str, sha: &str) -> Result<(String, String), String> {
    if !valid_hash(sha) {
        return Err("invalid commit hash".into());
    }
    let info = git(cwd, &["show", "-s", "--no-show-signature", "--no-notes", "--format=%P%x00%B", sha, "--"], false)?;
    let (parents, message) = info.split_once('\0').ok_or("could not read commit metadata")?;
    let parent = match parents.split_whitespace().next() {
        Some(parent) if valid_hash(parent) => parent.to_owned(),
        Some(_) => return Err("invalid parent hash".into()),
        None => empty_tree(cwd)?,
    };
    Ok((parent, message.trim_end().to_owned()))
}

fn changed_files(cwd: &str, before: &str, after: Option<&str>) -> Result<(usize, Vec<Value>), String> {
    let mut args = vec!["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--raw", "--numstat", "-z", before];
    args.extend(after);
    args.push("--");
    let raw = git(cwd, &args, false)?;
    // A worktree file with changed stat metadata can appear in --raw even
    // when its contents are unchanged. Numstat omits that record entirely.
    let files: Vec<_> = gitlog::parse_changes(&raw).into_iter()
        .filter(|f| f.stats.is_some() || f.binary).collect();
    let count = files.len();
    let files: Vec<Value> = files.into_iter().take(500).map(|f| {
        json!({"path": f.path, "code": f.code, "stats": f.stats})
    }).collect();
    Ok((count, files))
}

pub fn commit(cwd: &str, sha: &str) -> Result<(), String> {
    let cwd = root(cwd)?;
    let (parent, message) = commit_metadata(&cwd, sha)?;
    let (count, files) = changed_files(&cwd, &parent, Some(sha))?;
    publish(json!({"message": message.chars().take(12000).collect::<String>(), "files": files, "count": count}))
}

pub fn compare_local(cwd: &str, sha: &str) -> Result<(), String> {
    let cwd = root(cwd)?;
    if !valid_hash(sha) { return Err("invalid commit hash".into()); }
    let revision = resolve(&cwd, sha)?;
    let (count, files) = changed_files(&cwd, &revision, None)?;
    publish(json!({"root": cwd, "files": files, "count": count}))
}

pub(crate) fn valid_path(path: &str) -> bool {
    !path.is_empty() && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

fn worktree_base(cwd: &str) -> Result<String, String> {
    resolve(cwd, "HEAD").or_else(|_| empty_tree(cwd))
}

// Absent = unavailable, null = Git classified it as binary, [0, 0] = no changed lines.
fn numstat(output: &str) -> impl Iterator<Item = (&str, Option<[u64; 2]>)> {
    output.split('\0').filter_map(|record| {
        let mut fields = record.splitn(3, '\t');
        let (add, remove, path) = (fields.next()?, fields.next()?, fields.next()?);
        // --no-index may put the two paths in separate NUL fields. Its caller
        // already knows the path and only consumes the first record's counts.
        let lines = if (add, remove) == ("-", "-") {
            None
        } else {
            Some([add.parse().ok()?, remove.parse().ok()?])
        };
        Some((path, lines))
    })
}

pub fn worktree_stats(cwd: &str, request: &str) -> Result<(), String> {
    // Only compute/display stats for the paths the sidebar is showing.
    let files: Vec<(String, bool)> = serde_json::from_str(request).map_err(|e| e.to_string())?;
    if files.len() > 300 || files.iter().any(|(path, _)| !valid_path(path)) {
        return Err("expected up to 300 repository paths".into());
    }
    let cwd = root(cwd)?;
    let mut stats = BTreeMap::new();
    let tracked: BTreeSet<&str> = files.iter()
        .filter_map(|(path, untracked)| (!untracked).then_some(path.as_str())).collect();
    let flags = ["--numstat", "-z", "--no-relative", "--no-renames", "--no-ext-diff", "--no-textconv", "--no-color"];
    if !tracked.is_empty() {
        let base = worktree_base(&cwd)?;
        let mut args = vec!["diff"];
        args.extend(flags);
        args.extend([&base[..], "--"]);
        if let Ok(output) = git(&cwd, &args, false) {
            stats.extend(numstat(&output).filter(|(path, _)| tracked.contains(path))
                .map(|(path, lines)| (path.to_owned(), lines)));
        }
    }
    // Git needs a separate no-index diff for each untracked file. Bound the
    // work of a background refresh and leave an absent count for skipped files.
    let started = Instant::now();
    for (path, untracked) in &files {
        if started.elapsed() >= Duration::from_secs(2) { break; }
        if !untracked || tracked.contains(path.as_str()) { continue; }
        let Ok(meta) = std::fs::symlink_metadata(Path::new(&cwd).join(&path)) else { continue };
        if !(meta.is_file() || meta.is_symlink()) || meta.len() > (LIMIT * 4) as u64 { continue; }
        let mut args = vec!["diff", "--no-index"];
        args.extend(flags);
        let local = format!("./{path}");
        args.extend(["--", "/dev/null", &local[..]]);
        if let Ok(output) = git(&cwd, &args, true)
            && let Some((_, lines)) = numstat(&output).next() {
            stats.insert(path.clone(), lines);
        }
    }
    publish(json!(stats))
}

fn diff_args<'a>(args: &mut Vec<&'a str>, context: &'a str) {
    args.extend(["--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", context]);
}

fn file_patch(cwd: &str, path: &str, before: &str, after: Option<&str>, context: &str) -> Result<String, String> {
    let mut args = vec!["diff"];
    diff_args(&mut args, context);
    args.push(before);
    args.extend(after);
    args.extend(["--", path]);
    let out = git(cwd, &args, false)?;
    if !out.is_empty() || after.is_some() {
        return Ok(out);
    }
    let untracked = git(cwd, &["ls-files", "--others", "--exclude-standard", "-z", "--", path], false)?;
    if !untracked.split('\0').any(|entry| entry == path) {
        return Ok(out);
    }
    let mut args = vec!["diff", "--no-index"];
    diff_args(&mut args, context);
    let local = format!("./{path}");
    args.extend(["--", "/dev/null", &local[..]]);
    git(cwd, &args, true)
}

fn context_only(text: &str) -> Vec<diffparse::Row> {
    use diffparse::{Kind, Row, Side};
    if text.contains('\0') { return vec![Row::Meta("binary file".into())]; }
    text.lines().enumerate().map(|(i, content)| {
        let left = Side { no: Some(i + 1), kind: Kind::Context,
            text: content.trim_end_matches('\r').replace('\t', "    ") };
        Row::Pair { right: left.clone(), left }
    }).collect()
}

type Spans = Vec<Vec<(usize, usize, char)>>;

fn collect_highlights(rows: &[diffparse::Row], path: &str) -> [Spans; 2] {
    let [mut left, mut right] = [vec![], vec![]];
    for row in rows {
        let diffparse::Row::Pair { left: old, right: new } = row else { continue };
        if let Some(n) = old.no {
            if n != left.len() + 1 { return Default::default(); }
            left.push(old.text.as_str());
        }
        if let Some(n) = new.no {
            if n != right.len() + 1 { return Default::default(); }
            right.push(new.text.as_str());
        }
    }
    [crate::highlight::display_spans(path, &left), crate::highlight::display_spans(path, &right)]
}

fn encode_diff(diff: &diffparse::Parsed, path: &str, full: bool) -> Option<String> {
    if diff.rows.len() > 20000 { return None; }
    let [left, right] = if full && !diff.binary { collect_highlights(&diff.rows, path) } else { Default::default() };
    let mut columns = [0, 0];
    let side = |s: &diffparse::Side, spans: Option<&Spans>| {
        let kind = match s.kind {
            diffparse::Kind::Removed => "removed",
            diffparse::Kind::Added => "added",
            _ => "",
        };
        let runs = s.no.and_then(|n| spans?.get(n.checked_sub(1)?)).filter(|runs| !runs.is_empty());
        if let Some(runs) = runs { json!([s.no, s.text, kind, runs]) } else { json!([s.no, s.text, kind]) }
    };
    let mut encode = |highlighted: bool| {
        let rows: Vec<Value> = diff.rows.iter().map(|r| match r {
            diffparse::Row::Meta(text) => json!(text),
            diffparse::Row::Pair { left: old, right: new } => {
                columns[0] = columns[0].max(old.text.width());
                columns[1] = columns[1].max(new.text.width());
                json!([side(old, highlighted.then_some(&left)), side(new, highlighted.then_some(&right))])
            }
        }).collect();
        let wire = json!({"added": diff.added, "removed": diff.removed, "rows": rows, "columns": columns,
            "full": full, "highlightLimited": full && !highlighted});
        serde_json::to_string(&wire).ok().filter(|s| s.len() <= JSON_LIMIT)
    };
    encode(true).or_else(|| full.then(|| encode(false)).flatten())
}

pub fn diff(cwd: &str, path: &str, sha: Option<&str>, with_local: bool) -> Result<(), String> {
    if !valid_path(path) {
        return Err("invalid repository path".into());
    }
    let cwd = root(cwd)?;
    let before = if with_local {
        let sha = sha.filter(|sha| valid_hash(sha)).ok_or("invalid commit hash")?;
        resolve(&cwd, sha)?
    } else if let Some(sha) = sha {
        commit_metadata(&cwd, sha)?.0
    } else {
        worktree_base(&cwd)?
    };
    let after = if with_local { None } else { sha };
    for full in [true, false] {
        let context = if full { FULL } else { CHANGES };
        let patch = match file_patch(&cwd, path, &before, after, context) {
            Ok(patch) => patch,
            Err(err) if full && err == OUTPUT_LIMIT => continue,
            Err(err) => return Err(err),
        };
        let mut parsed = diffparse::parse(&patch);
        if parsed.rows.is_empty() && !patch.is_empty() {
            let object = format!("{before}:{path}");
            if full {
                match git(&cwd, &["show", &object], false) {
                    Ok(text) => parsed.rows = context_only(&text),
                    Err(err) if err == OUTPUT_LIMIT => continue,
                    Err(_) => {}
                }
            }
            parsed.rows.insert(0, diffparse::Row::Meta("File mode or metadata changed".into()));
        }
        if let Some(wire) = encode_diff(&parsed, path, full) {
            println!("{wire}");
            return Ok(());
        }
    }
    Err("Diff is too large to display, even with unchanged context omitted".into())
}
