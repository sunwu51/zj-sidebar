#!/usr/bin/env python3
"""Exercise user-triggered Git writes in a disposable repo and local bare remote."""

import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


helper = Path(sys.argv[1]).resolve()
env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
    env.pop(key, None)


def git(repo, *args, input=None):
    return subprocess.run(
        ["git", "-c", "core.hooksPath=" + os.devnull, *args], cwd=repo,
        env=env, input=input, capture_output=True, text=True, check=True,
    ).stdout


def identity(repo):
    git(repo, "config", "user.name", "Herdr Fixture")
    git(repo, "config", "user.email", "fixture@example.invalid")
    git(repo, "config", "core.hooksPath", os.devnull)
    git(repo, "config", "commit.gpgsign", "false")


def message(repo, subject):
    result = f"{subject.rstrip()}\n\nAgent: codex"
    assert git(repo, "interpret-trailers", "--parse", input=result) == "Agent: codex\n"
    return result


def snapshot(repo):
    result = subprocess.check_output([helper, "git-action-state", repo], env=env, text=True)
    state = json.loads(result)
    headers = dict(record[9:].split(" ", 1) for record in state["status"].split("\0") if record.startswith("# branch."))
    return {"branch": headers["head"], "oid": headers["oid"]}


def action(repo, op, *, expected=None, error=None, **fields):
    request = {**(snapshot(repo) if expected is None else expected), "op": op, **fields}
    result = subprocess.run(
        [helper, "git-mutate", repo, json.dumps(request)], env=env,
        capture_output=True, text=True, timeout=15,
    )
    if error:
        assert result.returncode and error in result.stderr, (request, result)
        return
    assert result.returncode == 0, (request, result.stderr)
    return json.loads(result.stdout)


with TemporaryDirectory(prefix="zjsb-herdr-actions-") as tmp:
    work = Path(tmp).resolve()
    repo = work / "repo"
    repo.mkdir()
    git(repo, "init", "-q", "-b", "main")
    identity(repo)
    for name in ["selected.txt", "excluded.txt", "deleted.txt"]:
        (repo / name).write_text("base\n")
    git(repo, "add", ".")
    git(repo, "commit", "-qm", message(repo, "Base"))
    base = git(repo, "rev-parse", "HEAD").strip()
    (repo / "selected.txt").write_text("staged content to be replaced\n")
    (repo / "excluded.txt").write_text("must remain staged\n")
    git(repo, "add", "selected.txt", "excluded.txt")
    (repo / "selected.txt").write_text("final working copy\n")
    git(repo, "rm", "deleted.txt")
    unusual = "literal [match] *\t行.txt"
    (repo / unusual).write_text("untracked\n")
    commit_message = message(repo, "只提交选择的文件\n\nMultiline body")

    changed = json.loads(subprocess.check_output([helper, "git-compare-local", repo, base], env=env, text=True))
    assert {file["path"] for file in changed["files"]} == {"selected.txt", "excluded.txt", "deleted.txt"}
    stale = snapshot(repo)
    git(repo, "switch", "-c", "temporary")
    index = (repo / ".git/index").read_bytes()
    action(repo, "commit", expected=stale, paths=[unusual], message=commit_message, error="current branch or HEAD changed")
    assert (repo / ".git/index").read_bytes() == index
    git(repo, "switch", "main")
    action(repo, "commit", paths=[unusual, "selected.txt", "deleted.txt"], message=commit_message)
    assert git(repo, "show", "-s", "--format=%B").strip() == commit_message
    assert git(repo, "show", "HEAD:selected.txt") == "final working copy\n"
    assert set(git(repo, "diff-tree", "--no-commit-id", "--name-only", "-r", "-z", "HEAD").split("\0")) == {
        unusual, "selected.txt", "deleted.txt", "",
    }
    assert git(repo, "diff", "--cached", "--name-only") == "excluded.txt\n"
    assert git(repo, "show", "HEAD:excluded.txt") == "base\n"
    print("ok  selected-file commit, staged deletion, literal new path, multiline message, unselected index")

    committed = snapshot(repo)
    action(repo, "reset", mode="hard", sha=base, error="type the first eight characters")
    assert snapshot(repo) == committed
    action(repo, "reset", mode="soft", sha=base)
    assert snapshot(repo)["oid"] == base
    assert "excluded.txt" in git(repo, "diff", "--cached", "--name-only")
    action(repo, "reset", mode="mixed", sha=committed["oid"])
    assert not git(repo, "diff", "--cached", "--name-only")
    assert (repo / "excluded.txt").read_text() == "must remain staged\n"
    (repo / ".git/MERGE_HEAD").write_text(base + "\n")
    action(repo, "reset", mode="soft", sha=base, error="finish or abort the merge")
    (repo / ".git/MERGE_HEAD").unlink()
    print("ok  reset modes, protected hard reset, and operation/branch guards")

    action(repo, "stash")
    assert not git(repo, "status", "--porcelain")
    action(repo, "stash-pop")
    assert (repo / "excluded.txt").read_text() == "must remain staged\n"
    action(repo, "new-branch", name="fixture/branch")
    action(repo, "rename-branch", name="fixture/renamed")
    assert snapshot(repo)["branch"] == "fixture/renamed"
    action(repo, "switch-branch", name="main")
    action(repo, "tag", sha=base, name="base-fixture")
    assert git(repo, "rev-parse", "base-fixture").strip() == base

    remote = work / "remote.git"
    git(work, "init", "-q", "--bare", "-b", "main", str(remote))
    git(repo, "remote", "add", "origin", str(remote))
    action(repo, "pull-ff", error="no upstream")
    git(repo, "push", "-u", "origin", "main")
    git(work, "clone", "-q", str(remote), "peer")
    peer = work / "peer"
    identity(peer)
    (peer / "incoming.txt").write_text("incoming remote change\n")
    git(peer, "add", "incoming.txt")
    git(peer, "commit", "-qm", message(peer, "Incoming"))
    git(peer, "push")
    action(repo, "fetch")
    action(repo, "pull-ff")
    assert (repo / "incoming.txt").read_text() == "incoming remote change\n"
    action(repo, "commit", paths=["excluded.txt"], message=message(repo, "Publish fixture"))
    action(repo, "push")
    assert git(remote, "rev-parse", "refs/heads/main").strip() == snapshot(repo)["oid"]
    print("ok  branch menu switch/rename/stash/fetch/pull/push with a local-only remote")

    git(peer, "switch", "-c", "feature/checkout-test")
    git(peer, "push", "-u", "origin", "feature/checkout-test")
    git(repo, "remote", "add", "team/backup", str(remote))
    action(repo, "fetch")
    git(repo, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main")
    refs = json.loads(subprocess.check_output([helper, "git-branches", repo], env=env, text=True))
    items = {item["id"]: item for item in refs["items"]}
    source = "refs/remotes/team/backup/feature/checkout-test"
    assert items[source]["localName"] == "feature/checkout-test"
    assert "refs/remotes/origin/HEAD" not in items
    action(repo, "switch-branch", remoteRef="refs/remotes/origin/HEAD", error="invalid branch name")
    action(repo, "switch-branch", remoteRef=source)
    assert snapshot(repo)["branch"] == "feature/checkout-test"
    assert git(repo, "rev-parse", "--symbolic-full-name", "@{u}").strip() == source
    action(repo, "switch-branch", name="main")
    action(repo, "switch-branch", remoteRef="refs/remotes/origin/feature/checkout-test",
           error="already exists and does not track this remote")
    assert snapshot(repo)["branch"] == "main"
    action(repo, "switch-branch", remoteRef=source)
    assert snapshot(repo)["oid"] == git(repo, "rev-parse", source).strip()
    print("ok  remote checkout creates a same-name tracking branch and preserves existing local branches")
