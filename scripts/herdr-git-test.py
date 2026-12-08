#!/usr/bin/env python3
"""Exercise the helper with a real repo, including merges and unusual paths."""

import json
import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory


helper = Path(sys.argv[1]).resolve()


def fixture(repo):
    def git(*args, text=None):
        return subprocess.run(
            ["git", "-c", "user.name=Herdr Test", "-c", "user.email=herdr@example.invalid",
             "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args],
            cwd=repo, input=text, capture_output=True, text=True, check=True,
        ).stdout

    def commit(subject, *args):
        message = f"{subject}\n\nAgent: codex\n"
        assert git("interpret-trailers", "--parse", text=message) == "Agent: codex\n"
        git(*args, "-F", "-", text=message)
        return git("rev-parse", "HEAD").strip()

    git("init", "-q", "-b", "main")
    (repo / "tracked.txt").write_text("original line\n")
    (repo / "deleted.txt").write_text("deleted content\n")
    clean_sql = repo / "timestamp-only.sql"
    clean_sql.write_text("SELECT 1;\n")
    (repo / "tracked-image.dat").write_bytes(b"\x00\x01old")
    history_path = "history/[review] *.txt"
    (repo / "history").mkdir()
    (repo / history_path).write_text("original literal path\n")
    source = [
        "// unchanged top of the file",
        'const icon = "你好🙂"; const amount = 42;',
        *(f"const item{i} = {i};" for i in range(3, 51)),
        "// unchanged bottom of the file",
    ]
    (repo / "example.ts").write_text("\n".join(source) + "\n")
    large = ["x" * 180] * 13000
    large[6500] = "old pivot"
    (repo / "large.txt").write_text("\n".join(large) + "\n")
    git("add", ".")
    root_sha = commit("Initial files", "commit")
    git("switch", "-qc", "review-side")
    (repo / "feature.txt").write_text("committed feature line\n")
    git("add", ".")
    feature_sha = commit("Add feature", "commit")
    git("switch", "-q", "main")
    (repo / "main.txt").write_text("another branch\n")
    (repo / "history/r alternate.txt").write_text("not the literal path\n")
    git("add", ".")
    commit("Main branch work", "commit")
    git("merge", "--no-ff", "--no-commit", "review-side")
    merge_sha = commit("Merge review branch", "commit")
    git("update-ref", "refs/remotes/origin/main", merge_sha)
    git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main")
    # The counts/diff must compare HEAD with the final file, not add together
    # the staged delta and an unstaged rewrite of it.
    (repo / "tracked.txt").write_text("temporary staged line\nextra staged line\n")
    git("add", "tracked.txt")
    (repo / "tracked.txt").write_text("changed line\n")
    (repo / "deleted.txt").unlink()
    (repo / "staged.txt").write_text("staged content\n")
    git("add", "staged.txt")
    (repo / "new").mkdir()
    strange = "new/[review] * note.txt"
    (repo / strange).write_text("untracked content\n")
    (repo / "image.dat").write_bytes(b"\x00\x01\x02\x03")
    (repo / "tracked-image.dat").write_bytes(b"\x00\x01new")
    # Checkout or touching files can invalidate their index stat cache while
    # leaving content unchanged. Git then prints raw records without numstat.
    os.utime(clean_sql, (1577836800, 1577836800))
    source[16] = 'const value = "' + "scroll".ljust(670, "x") + 'RIGHT_END";'
    (repo / "example.ts").write_text("\n".join(source) + "\n")
    large[6500] = "new pivot"
    (repo / "large.txt").write_text("\n".join(large) + "\n")
    return root_sha, feature_sha, merge_sha, strange


def exercise(repo):
    root_sha, feature_sha, merge_sha, strange = fixture(repo)

    def query(*args, cwd=repo):
        result = subprocess.run([helper, args[0], cwd, *args[1:]], capture_output=True, text=True, check=True)
        return json.loads(result.stdout)

    # The right panel may be beside a shell several directories into the repo.
    assert query("git-log", "2", cwd=repo / "new")["more"]
    log = query("git-log", "20")
    assert Path(log["root"]) == repo and not log["more"]
    assert len(log["entries"]) == 4
    assert log["entries"][0]["sha"] == merge_sha
    assert any(glyph == "╮" for glyph, _ in log["entries"][0]["node"])
    assert len({lane for glyph, lane in log["entries"][0]["node"] if glyph != " "}) > 1
    assert any(c["sha"] == feature_sha and "review-side" in c["refs"] for c in log["entries"])
    branches = query("git-branches")
    assert branches["current"] == "main"
    assert {b["id"] for b in branches["items"]} == {
        "refs/heads/main", "refs/heads/review-side", "refs/remotes/origin/main"
    }
    assert [c["sha"] for c in query("git-log", "20", "refs/heads/review-side", "")["entries"]] == [
        feature_sha, root_sha
    ]
    assert query("git-log", "1", "", "Initial files")["entries"][0]["sha"] == root_sha
    combined = query("git-log", "20", "", "author:HERDR & file:tracked.txt & msg:'Initial files'")
    assert combined["filtered"] and [c["sha"] for c in combined["entries"]] == [root_sha]
    assert query("git-log", "20", "", f"hash:{root_sha[:9]}")["entries"][0]["sha"] == root_sha
    assert not query("git-log", "20", "refs/heads/review-side", f"hash:{merge_sha[:9]}")["entries"]
    literal_history = query("git-log", "20", "", "", "history/[review] *.txt")
    assert literal_history["filtered"] and [c["sha"] for c in literal_history["entries"]] == [root_sha]

    def contents(diff, side, kind):
        return [r[side][1] for r in diff["rows"] if isinstance(r, list) and r[side][2] == kind]

    modified = query("git-diff", "tracked.txt", cwd=repo / "new")
    assert contents(modified, 0, "removed") == ["original line"]
    assert contents(modified, 1, "added") == ["changed line"]
    assert contents(query("git-diff", "staged.txt"), 1, "added") == ["staged content"]
    assert contents(query("git-diff", "deleted.txt"), 0, "removed") == ["deleted content"]
    assert contents(query("git-diff", strange), 1, "added") == ["untracked content"]
    assert "binary file differs" in query("git-diff", "image.dat")["rows"]
    compared = {f["path"]: f for f in query("git-compare-local", merge_sha)["files"]}
    assert "timestamp-only.sql" not in compared, compared
    assert compared["tracked-image.dat"] == {"path": "tracked-image.dat", "code": "M", "stats": None}
    assert compared["example.ts"]["stats"] == [1, 1]

    special = "new/tab\tand\nnewline.txt"
    (repo / special).write_text("first line\nlast line without a newline")
    (repo / "-").write_text("dash filename\n")
    (repo / "empty").touch()
    tracked = ["tracked.txt", "staged.txt", "deleted.txt", "example.ts"]
    fresh = [strange, special, "image.dat", "-", "empty"]
    index = (repo / ".git/index").read_bytes()
    changes = query("git-worktree-stats",
                    json.dumps([[path, False] for path in tracked] + [[path, True] for path in fresh]),
                    cwd=repo / "new")
    assert changes == {
        "tracked.txt": [1, 1], "staged.txt": [1, 0], "deleted.txt": [0, 1], "example.ts": [1, 1],
        strange: [1, 0], special: [2, 0], "image.dat": None, "-": [1, 0], "empty": [0, 0],
    }, changes
    assert (repo / ".git/index").read_bytes() == index
    assert contents(query("git-diff", "-"), 1, "added") == ["dash filename"]

    full = query("git-diff", "example.ts")
    assert full["full"] and not full["highlightLimited"]
    assert full["columns"][1] > full["columns"][0] + 600
    sides = [[row[side] for row in full["rows"] if isinstance(row, list) and row[side][0] is not None]
             for side in (0, 1)]
    for rows in sides:
        assert len(rows) == 51 and rows[0][1].endswith("top of the file") and rows[-1][1].endswith("bottom of the file")
    assert sides[1][16][1].endswith('RIGHT_END";')
    line = sides[1][1]
    text = line[1].encode("utf-16-le")
    highlights = [(text[a * 2:b * 2].decode("utf-16-le"), kind) for a, b, kind in line[3]]
    assert highlights.count(("const", "k")) == 2 and ("42", "n") in highlights, highlights
    large = query("git-diff", "large.txt")
    assert not large["full"] and len(large["rows"]) < 12
    assert contents(large, 1, "added") == ["new pivot"]

    detail = query("git-commit", merge_sha)
    assert detail["files"] == [{"code": "A", "path": "feature.txt", "stats": [1, 0]}]
    assert detail["message"].startswith("Merge review branch")
    assert contents(query("git-diff", "feature.txt", merge_sha), 1, "added") == ["committed feature line"]
    assert contents(query("git-diff", "tracked.txt", root_sha), 1, "added") == ["original line"]
    local = query("git-diff", "tracked.txt", root_sha, "--local")
    assert contents(local, 0, "removed") == ["original line"]
    assert contents(local, 1, "added") == ["changed line"]

    rejected = subprocess.run([helper, "git-diff", repo, "../other"], capture_output=True, text=True)
    assert rejected.returncode != 0 and "invalid repository path" in rejected.stderr


def exercise_unborn(repo):
    subprocess.run(["git", "init", "-q", repo], check=True)
    file = repo / "before-first-commit.txt"
    file.write_text("staged\n")
    subprocess.run(["git", "-C", repo, "add", file.name], check=True)
    file.write_text("different\nplus another line\n")
    result = subprocess.check_output([helper, "git-worktree-stats", repo, json.dumps([[file.name, False]])], text=True)
    assert json.loads(result) == {file.name: [2, 0]}, result


if __name__ == "__main__":
    with TemporaryDirectory(prefix="zjsb-herdr-git-") as tmp:
        exercise(Path(tmp).resolve())
    with TemporaryDirectory(prefix="zjsb-herdr-unborn-") as tmp:
        exercise_unborn(Path(tmp).resolve())
    print("Herdr Git: real log/merge, commit diffs, worktree counts, and unborn HEAD passed")
