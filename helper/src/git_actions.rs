//! Explicit user-triggered Git writes for the Herdr frontend.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::git_views::{git, publish, remote_local_name, remotes, resolve, root, valid_hash, valid_path};

struct Snapshot {
    root: String,
    status: String,
    operation: Option<&'static str>,
}

impl Snapshot {
    fn read(cwd: &str) -> Result<Self, String> {
        let root = root(cwd)?;
        let status = git(&root, &["status", "--porcelain=v2", "--branch", "-z", "--no-renames", "--untracked-files=all"], false)?;
        let dir = git(&root, &["rev-parse", "--absolute-git-dir"], false)?;
        let dir = Path::new(dir.trim_end_matches('\n'));
        let operation = [
            ("rebase-merge", "rebase"), ("rebase-apply", "rebase or am"),
            ("MERGE_HEAD", "merge"), ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"), ("sequencer", "cherry-pick or revert"),
        ].into_iter().find_map(|(path, name)| dir.join(path).exists().then_some(name));
        Ok(Self { root, status, operation })
    }

    fn branch_field(&self, name: &str) -> Option<&str> {
        self.status.split('\0').find_map(|row| row.strip_prefix(name))
    }

    fn commit_files(&self) -> BTreeMap<&str, bool> {
        self.status.split('\0').filter_map(|row| {
            if let Some(path) = row.strip_prefix("? ") { return Some((path, true)); }
            row.starts_with("1 ").then(|| row.splitn(9, ' ').nth(8).map(|path| (path, false))).flatten()
        }).collect()
    }
}

pub fn state(cwd: &str) -> Result<(), String> {
    let snap = Snapshot::read(cwd)?;
    publish(json!({"root":snap.root,"status":snap.status,"operation":snap.operation}))
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    value[name].as_str().filter(|s| !s.is_empty() && !s.contains('\0')).ok_or_else(|| format!("missing or invalid {name}"))
}

fn branch_name(cwd: &str, name: &str) -> Result<(), String> {
    if name.starts_with('-') || name == "HEAD" {
        return Err("invalid branch name".into());
    }
    git(cwd, &["check-ref-format", &format!("refs/heads/{name}")], false)
        .map(|_| ()).map_err(|_| "invalid branch name".into())
}

fn checkout_remote(cwd: &str, reference: &str) -> Result<String, String> {
    let name = remote_local_name(reference, &remotes(cwd)?).ok_or("invalid remote-tracking ref")?;
    branch_name(cwd, name)?;
    git(cwd, &["check-ref-format", reference], false).map_err(|_| "invalid remote-tracking ref")?;
    let actual = git(cwd, &["for-each-ref", "--format=%(refname)%09%(symref)", reference], false)?;
    if !actual.lines().any(|line| line.strip_suffix('\t') == Some(reference)) {
        return Err("remote branch no longer exists or is a symbolic ref; refresh the branch list".into());
    }
    let local = format!("refs/heads/{name}");
    let refs = git(cwd, &["for-each-ref", "--format=%(refname)%09%(upstream)", &local], false)?;
    if let Some(upstream) = refs.lines().filter_map(|line| line.split_once('\t'))
        .find_map(|(id, upstream)| (id == local).then_some(upstream)) {
        if upstream != reference {
            return Err(format!("Local '{name}' already exists and does not track this remote. Switch to it from Local or rename it first."));
        }
        return git(cwd, &["switch", "--no-guess", "--", name], false);
    }
    git(cwd, &["switch", "--track", "-c", name, reference], false)
}

fn commit(snap: &Snapshot, value: &Value) -> Result<String, String> {
    let message = field(value, "message")?;
    if message.trim().is_empty() || message.len() > 32_000 {
        return Err("enter a non-empty commit message (at most 32 KB)".into());
    }
    let selected = value["paths"].as_array().ok_or("select at least one changed file")?;
    if selected.is_empty() || selected.len() > 300 {
        return Err("select between 1 and 300 changed files".into());
    }
    let changed = snap.commit_files();
    let mut paths = BTreeSet::new();
    let mut intent = Vec::new();
    for item in selected {
        let path = item.as_str().filter(|s| valid_path(s) && !s.contains(['\0', '\u{fffd}']))
            .ok_or("invalid repository path")?;
        let untracked = changed.get(path).ok_or("a selected file is no longer changed; refresh the list")?;
        if paths.insert(path) && *untracked { intent.push(path); }
    }
    if !intent.is_empty() {
        // Teach Git about new paths without staging their content. --only then
        // commits the selected working-tree versions, not the rest of the index.
        let mut add = vec!["add", "--intent-to-add", "--"];
        add.extend(intent);
        git(&snap.root, &add, false)?;
    }
    let mut args = vec!["commit", "--only", "--cleanup=verbatim", "-m", message, "--"];
    args.extend(paths);
    git(&snap.root, &args, false)
}

fn sha<'a>(cwd: &str, value: &'a Value) -> Result<&'a str, String> {
    let sha = field(value, "sha")?;
    if !valid_hash(sha) { return Err("invalid commit hash".into()); }
    resolve(cwd, sha)?;
    Ok(sha)
}

pub fn mutate(cwd: &str, request: &str) -> Result<(), String> {
    let value: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let op = field(&value, "op")?;
    let snap = Snapshot::read(cwd)?;
    let cwd = snap.root.as_str();
    let branch = snap.branch_field("# branch.head ").ok_or("could not read current branch")?;
    let oid = snap.branch_field("# branch.oid ").ok_or("could not read HEAD")?;
    if value["branch"].as_str() != Some(branch) || value["oid"].as_str() != Some(oid) {
        return Err("the current branch or HEAD changed; reopen this dialog and review the operation".into());
    }
    if op != "fetch" && let Some(operation) = snap.operation {
        return Err(format!("finish or abort the {operation} in your terminal before running this action"));
    }
    if op != "fetch" && snap.status.split('\0').any(|row| row.starts_with("u ")) {
        return Err("resolve unmerged files before running this action".into());
    }
    let attached = || (branch != "(detached)").then_some(branch).ok_or("this action requires a current branch");
    let upstream = || snap.branch_field("# branch.upstream ").ok_or("this branch has no upstream");
    let result = match op {
        "commit" => commit(&snap, &value),
        "fetch" => git(cwd, &["fetch", "--all", "--prune"], false),
        "pull-ff" | "pull-merge" | "pull-rebase" => {
            attached()?;
            upstream()?;
            let args: &[&str] = match op {
                "pull-ff" => &["pull", "--ff-only", "--no-rebase", "--no-autostash"],
                "pull-merge" => &["pull", "--no-rebase", "--ff", "--no-edit", "--no-autostash"],
                _ => &["pull", "--rebase", "--no-autostash"],
            };
            git(cwd, args, false)
        }
        "push" => {
            attached()?;
            upstream()?;
            let remote = git(cwd, &["config", "--get", &format!("branch.{branch}.remote")], false)?;
            let target = git(cwd, &["config", "--get", &format!("branch.{branch}.merge")], false)?;
            let target = target.trim_end_matches('\n');
            if !target.starts_with("refs/heads/") || target.contains('\n') {
                return Err("the upstream is not a single remote branch".into());
            }
            git(cwd, &["push", "--no-mirror", "--no-follow-tags", "--", remote.trim_end_matches('\n'), &format!("{oid}:{target}")], false)
        }
        "stash" => git(cwd, &["stash", "push", "--include-untracked"], false),
        "stash-pop" => git(cwd, &["stash", "pop"], false),
        "new-branch" => {
            let name = field(&value, "name")?;
            branch_name(cwd, name)?;
            match value["sha"].as_str() {
                Some(_) => git(cwd, &["switch", "-c", name, sha(cwd, &value)?], false),
                None => git(cwd, &["switch", "-c", name], false),
            }
        }
        "switch-branch" => {
            if value.get("remoteRef").is_some() {
                checkout_remote(cwd, field(&value, "remoteRef")?)
            } else {
                let name = field(&value, "name")?;
                branch_name(cwd, name)?;
                git(cwd, &["switch", "--no-guess", "--", name], false)
            }
        }
        "rename-branch" => {
            attached()?;
            let name = field(&value, "name")?;
            branch_name(cwd, name)?;
            git(cwd, &["branch", "-m", "--", name], false)
        }
        "checkout-revision" => {
            let revision = match value["sha"].as_str() {
                Some(_) => sha(cwd, &value)?.to_owned(),
                None => resolve(cwd, field(&value, "name")?)?,
            };
            git(cwd, &["switch", "--detach", &revision], false)
        }
        "tag" => {
            let name = field(&value, "name")?;
            if name.starts_with('-') { return Err("invalid tag name".into()); }
            git(cwd, &["tag", "--", name, sha(cwd, &value)?], false)
        }
        "cherry-pick" | "revert" => {
            let sha = sha(cwd, &value)?;
            let parents = git(cwd, &["rev-list", "--parents", "-n", "1", sha], false)?;
            let mut args = vec![op, "--no-edit"];
            if parents.split_whitespace().count() > 2 { args.extend(["-m", "1"]); }
            args.push(sha);
            git(cwd, &args, false)
        }
        "reset" => {
            attached()?;
            let sha = sha(cwd, &value)?;
            let mode = match value["mode"].as_str() {
                Some("mixed") => "--mixed",
                Some("soft") => "--soft",
                Some("keep") => "--keep",
                Some("hard") if value["confirm"].as_str() == Some(&sha[..8]) => "--hard",
                Some("hard") => return Err("type the first eight characters of the target SHA to confirm Hard Reset".into()),
                _ => return Err("choose a reset mode".into()),
            };
            git(cwd, &["reset", mode, sha], false)
        }
        _ => return Err("unknown Git action".into()),
    }?;
    publish(json!({"output": result.trim().chars().take(2400).collect::<String>()}))
}
