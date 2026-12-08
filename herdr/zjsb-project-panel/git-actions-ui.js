import { div } from "gpui-kit";
import { h_flex, Input, InputState, Textarea, TextareaState, v_flex } from "gpui-base";
import { checking, closeOverlay, layoutOptions, notify, openOverlay, setShared, theme } from "herdr";
import { parseGit, projectSize } from "./data.js";
import { GIT_CHANGED, helperQuery, label, list, MOD, navButton, oneLine, pathLabel, query } from "./ui.js";

const ACTIONS = {
  "pull-ff": ["Pull (fast-forward only)", "Update from the upstream only if no merge or rebase is needed."],
  "pull-merge": ["Pull (merge)", "Fetch the upstream and merge it into the current branch."],
  "pull-rebase": ["Pull (rebase)", "Fetch the upstream and replay local commits on top of it. This can rewrite local commits."],
  fetch: ["Fetch", "Fetch all remotes and prune stale remote-tracking refs. Local files will not change."],
  push: ["Push", "Push the current HEAD to its tracked upstream. This does not force-push."],
  stash: ["Stash changes", "Stash staged, unstaged and untracked files in this repository."],
  "stash-pop": ["Apply latest stash", "Apply the latest stash and drop it if applying succeeds."],
  "new-branch": ["New branch", "Create and switch to a new local branch.", "Branch name"],
  "switch-branch": ["Switch branch", "Switch to a local branch, or check out a fetched remote branch.", "Search branches"],
  "rename-branch": ["Rename branch", "Rename the current local branch.", "New branch name"],
  "checkout-revision": ["Checkout revision", "Check out the selected revision in detached HEAD mode."],
  tag: ["New tag", "Create a local tag at this commit. It will not be pushed.", "Tag name"],
  "cherry-pick": ["Cherry-pick", "Apply this commit to the current checkout. For merge commits, use the first parent."],
  revert: ["Revert commit", "Create a new commit reversing this commit. For merge commits, use the first parent."],
  reset: ["Reset current branch to here", "Move the current branch to the selected commit. This does not push to the remote."],
};

const RESET_MODES = [
  ["mixed", "Mixed", "Keep working files as they are; reset the index to the target."],
  ["soft", "Soft", "Move the branch only; keep the index and all working files."],
  ["keep", "Keep", "Update files to the target, but refuse to overwrite local changes."],
  ["hard", "Hard", "Discard staged and unstaged changes. Git may also remove untracked files that are in the way."],
];
const upstreamAction = op => op.startsWith("pull-") || op === "push";
const branchAction = op => upstreamAction(op) || op === "reset" || op === "rename-branch";

export function openBranchMenu(context, git, size) {
  openOverlay({ mod: MOD, kind: "popup", at: "pointer", width: size(268), height: size(455),
    props: { ...context, view: "branch-menu", branch: git.branch, upstream: git.upstream } });
}

export function openGitAction(context, op, sha, branch) {
  openOverlay({ mod: MOD, kind: "dialog", modal: true, width: op === "commit" ? 0.70 : 0.59,
    height: op === "commit" ? 0.76 : op === "reset" || op === "switch-branch" ? 0.62 : 0.51,
    props: { ...context, view: op === "commit" ? "commit-worktree" : "git-action",
      op, ...(sha ? { sha } : {}), ...(branch ? { branch } : {}) } });
}

export class BranchMenu {
  constructor(spec) { this.spec = spec; }

  render() {
    const t = theme(), size = projectSize(layoutOptions());
    const { cwd, on, helper, overlay, branch, upstream } = this.spec;
    const context = { cwd, on, ...(helper ? { helper } : {}) };
    const actions = ["commit", "pull-ff", "pull-merge", "pull-rebase", "fetch", "push", "stash",
      "stash-pop", "switch-branch", "checkout-revision", "new-branch", "rename-branch"];
    return v_flex().size_full().p(6).gap(4).bg(t.surface).overflow_y_scrollbar()
      .child(label(branch === "(detached)" ? "Detached HEAD" : oneLine(branch || ""), t.foreground)
        .font_semibold().px(6).text_size(size(12)))
      .child(label(upstream ? "Tracks " + upstream : "No tracked upstream", t.muted).px(6).text_size(size(10)))
      .children(actions.map(op => navButton(op, op === "commit" ? "Commit…" : ACTIONS[op][0], t, size,
        (!branchAction(op) || branch !== "(detached)") && (!upstreamAction(op) || Boolean(upstream)), () => {
          closeOverlay(overlay);
          openGitAction(context, op, null, branch);
        }).w_full()));
  }
}

const panelText = (text, color, size) => div().px(12).py(5).text_size(size(12)).text_color(color).child(text);

class RepositoryDialog {
  constructor(spec, cx) {
    this.spec = spec;
    if (!checking()) cx.spawn(async cx => {
      try {
        this.state = await query(spec, "git-action-state");
        this.git = parseGit(this.state.status);
        this.block = this.git.branch !== spec.branch && spec.branch
          ? "The current branch changed. Reopen this dialog."
          : spec.op !== "fetch" && this.state.operation
            ? "Finish or abort the " + this.state.operation + " in your terminal first."
            : spec.op !== "fetch" && this.state.status.split("\0").some(row => row.startsWith("u "))
              ? "Resolve unmerged paths before running this operation." : null;
      } catch (error) {
        this.error = String(error);
      } finally {
        cx.notify();
      }
    });
  }

  run(payload, title, cx) {
    if (!this.git?.branch || !this.git?.oid || this.busy || this.block) return;
    this.busy = true;
    this.error = null;
    const { branch, oid } = this.git;
    cx.spawn(async cx => {
      let success = false;
      try {
        await helperQuery({ ...this.spec, cwd: this.state.root }, "git-mutate",
          [JSON.stringify({ ...payload, op: this.spec.op, branch, oid })], 120000);
        success = true;
      } catch (error) {
        this.error = String(error).slice(0, 2400);
      } finally {
        // Even a failed merge or stash pop can have changed the repository.
        setShared(GIT_CHANGED, Date.now());
        this.busy = false;
        cx.notify();
      }
      if (success) {
        notify({ title });
        closeOverlay(this.spec.overlay);
      }
    });
    cx.notify();
  }

  shell(title, t, size) {
    return v_flex().size_full().min_h(0).overflow_hidden().bg(t.surface).text_color(t.foreground).text_size(size(12))
      .child(h_flex().flex_none().h(size(43)).px(12).gap(8).items_center().border_b(1).border_color(t.border)
        .child(div().font_semibold().child(title))
        .child(label(oneLine(this.state?.root ?? this.spec.cwd ?? ""), t.muted).flex_1().min_w(0)))
      .when(Boolean(this.git), el => el.child(panelText(
        [this.git.branch, this.git.oid === "(initial)" ? "No commits yet" : this.git.oid?.slice(0, 8), this.git.upstream && "tracks " + this.git.upstream]
          .filter(Boolean).join("  ·  "), t.accent, size)));
  }

  status(t, size) {
    return div().flex_none()
      .when(Boolean(this.block), el => el.child(panelText(this.block, t.ansi1, size)))
      .when(Boolean(this.error), el => el.child(div().max_h(size(104)).overflow_y_scrollbar()
        .child(panelText(this.error, t.ansi1, size))))
      .when(!this.state && !this.error, el => el.child(panelText("Reading repository…", t.muted, size)));
  }

  footer(t, size, title, ready, submit) {
    return h_flex().flex_none().px(12).py(8).gap(8).justify_end().items_center().border_t(1).border_color(t.border)
      .child(navButton("cancel-action", "Cancel", t, size, !this.busy, () => closeOverlay(this.spec.overlay)))
      .child(navButton("confirm-action", this.busy ? "Running…" : title, t, size,
        Boolean(ready && this.git?.oid && !this.block && !this.busy), submit));
  }
}

export class GitActionDialog extends RepositoryDialog {
  constructor(spec, cx) {
    super(spec, cx);
    this.mode = "mixed";
    this.branchScope = "local";
    const placeholder = ACTIONS[spec.op]?.[2] ?? (spec.op === "reset" ? "Target SHA"
      : spec.op === "checkout-revision" && !spec.sha ? "Tag or revision" : "");
    this.name = placeholder ? InputState.new({ placeholder }) : null;
    this.name?.on("change", (_e, cx) => cx.notify());
    if (spec.op === "switch-branch" && !checking()) cx.spawn(async cx => {
      try {
        const branches = await query(spec, "git-branches");
        this.branches = branches.items;
      } catch (error) {
        this.branchError = String(error);
      }
      cx.notify();
    });
  }

  renderBranchPicker(t, size) {
    const branches = this.branches ?? [];
    const remote = this.branchScope === "remote", queryText = this.name.value().trim().toLowerCase();
    const choices = branches.filter(item => item.remote === remote &&
      item.name.toLowerCase().includes(queryText));
    const picked = choices.find(item => item.id === this.branchChoice);
    const existing = remote && picked && branches.find(item => !item.remote && item.name === picked.localName);
    const conflict = existing && existing.upstream !== picked.id;
    const description = picked && (remote
      ? !picked.localName ? "Update zjsb-helper on this machine to enable remote checkout."
        : conflict ? "The same-name local branch tracks a different ref or has no upstream."
        : existing ? "Switch to the existing local branch " + picked.localName + " without changing it."
          : "Create local " + picked.localName + " tracking " + picked.name + "."
      : picked.current ? "This is the current branch." : "Switch to local " + picked.name + ".");
    const changeScope = scope => (_e, cx) => {
      this.branchScope = scope;
      this.branchChoice = null;
      cx.notify();
    };
    return this.shell("Switch branch", t, size)
      .child(h_flex().flex_none().px(12).py(5).gap(6).items_center()
        .children([["Local", "local"], ["Remote", "remote"]].map(([title, scope]) =>
          navButton("branches-" + scope, title, t, size, !this.busy, changeScope(scope))
            .when(this.branchScope === scope, el => el.bg(t.selected).border_color(t.accent))))
        .child(div().flex_1().min_w(0).px(6).border_1().border_color(t.border).rounded(4)
          .child(Input.new(this.name).h(size(30)).text_size(size(12)).disabled(this.busy ?? false))))
      .when(remote, el => el.child(panelText("Showing fetched branches. Use Fetch in the branch menu to refresh.", t.muted, size)))
      .child(choices.length ? list("switch-" + this.branchScope, choices, size(30), item => item.id,
        item => h_flex().h(size(30)).px(12).gap(8).items_center().cursor_pointer().hover(row => row.bg(t.hover))
          .when(picked?.id === item.id, row => row.bg(t.selected))
          .child(label(picked?.id === item.id ? "●" : "○", t.accent).flex_none())
          .child(label(oneLine(item.name), t.foreground).flex_1().min_w(0))
          .when(item.current === true, row => row.child(label("Current", t.muted).flex_none())),
        (id, cx) => { if (!this.busy) { this.branchChoice = id; cx.notify(); } })
        : div().flex_1().child(panelText(this.branchError || (this.branches ? "No matching branches." : "Reading branches…"), t.muted, size)))
      .when(Boolean(description), el => el.child(panelText(description, conflict ? t.ansi1 : t.muted, size)))
      .child(this.status(t, size))
      .child(this.footer(t, size, remote ? "Checkout" : "Switch branch",
        picked && !picked.current && !conflict && (!remote || picked.localName), (_e, cx) => {
          if (!picked) return;
          this.run(remote ? { remoteRef: picked.id } : { name: picked.name },
            "Switched to " + (picked.localName || picked.name), cx);
        }));
  }

  render() {
    const { op, sha } = this.spec;
    const [title, description] = ACTIONS[op] ?? ["Git action", "Unknown action"];
    const t = theme(), size = projectSize(layoutOptions());
    if (op === "switch-branch") return this.renderBranchPicker(t, size);
    const name = this.name?.value().trim();
    const reset = op === "reset", hard = reset && this.mode === "hard";
    const confirmTitle = hard ? "Hard Reset" : reset ? "Reset branch" : title;
    const showInput = this.name && (!reset || hard);
    const ready = Boolean(ACTIONS[op]) && (!branchAction(op) || this.git?.branch !== "(detached)") &&
      (!upstreamAction(op) || this.git?.upstream) && (!showInput || name) && (!hard || name === sha?.slice(0, 8));
    const submit = (_e, cx) => this.run({ ...(sha ? { sha } : {}), ...(name ? { name } : {}),
      ...(reset ? { mode: this.mode, ...(hard ? { confirm: name } : {}) } : {}) }, title + " completed", cx);
    const content = v_flex().id("action-details").flex_1().min_h(0).overflow_y_scrollbar().gap(3)
        .child(panelText(description, t.foreground, size))
        .when(Boolean(sha), el => el.child(panelText("Target commit: " + sha, t.muted, size)))
        .when(Boolean(reset), el => el.child(v_flex().px(12).gap(4).children(RESET_MODES.map(([key, title, text]) =>
          h_flex().id("reset-" + key).min_h(size(32)).px(8).gap(8).items_center().rounded(4).cursor_pointer()
            .when(this.mode === key, row => row.bg(t.selected)).hover(row => row.bg(t.hover))
            .on_click((_e, cx) => { if (!this.busy) { this.mode = key; cx.notify(); } })
            .child(label((this.mode === key ? "●  " : "○  ") + title, key === "hard" ? t.ansi1 : t.accent).w(size(70)).flex_none())
            .child(div().flex_1().min_w(0).text_color(t.muted).child(text))))))
        .when(Boolean(hard), el => el.child(panelText("Hard Reset: type " + sha?.slice(0, 8) + " to confirm.", t.ansi1, size)))
        .when(Boolean(showInput), el => el.child(div().mx(12).px(6).border_1().border_color(t.border).rounded(4)
          .child(Input.new(this.name).h(size(31)).text_size(size(12)).disabled(this.busy ?? false))));
    return this.shell(title, t, size)
      .child(content)
      .child(this.status(t, size))
      .child(this.footer(t, size, confirmTitle, ready, submit));
  }
}

export class CommitDialog extends RepositoryDialog {
  constructor(spec, cx) {
    super(spec, cx);
    this.selected = new Set();
    this.message = TextareaState.new({ placeholder: "Commit message", rows: 3 });
    this.message.on("change", (_e, cx) => cx.notify());
  }

  render() {
    const t = theme(), size = projectSize(layoutOptions());
    const files = [...new Map((this.git?.files ?? []).map(file => [file.path, file])).values()];
    const canChoose = !this.busy && !this.block;
    const msg = this.message.value().trim();
    return this.shell("Commit selected files", t, size)
      .child(h_flex().flex_none().px(12).py(5).items_center().gap(8)
        .child(label(this.selected.size + " / " + files.length + " selected", t.muted).flex_1())
        .child(navButton("select-all", "Select all", t, size, canChoose && files.length > 0, (_e, cx) => {
          this.selected = new Set(files.map(file => file.path)); cx.notify();
        }))
        .child(navButton("clear-selected", "Clear", t, size, canChoose && this.selected.size > 0, (_e, cx) => {
          this.selected.clear(); cx.notify();
        })))
      .child(files.length ? list("commit-worktree-files", files, size(31), file => file.path,
        file => h_flex().h(size(31)).px(12).gap(9).items_center().cursor_pointer().hover(row => row.bg(t.hover))
          .when(this.selected.has(file.path), row => row.bg(t.selected))
          .child(label(this.selected.has(file.path) ? "☑" : "☐", t.accent).w(size(18)).flex_none())
          .child(label(file.code.replaceAll(".", "·"), t.muted).w(size(25)).flex_none())
          .child(pathLabel(file.path, t.foreground).flex_1().min_w(0)),
        (path, cx) => {
          if (!canChoose) return;
          if (this.selected.has(path)) this.selected.delete(path);
          else this.selected.add(path);
          cx.notify();
        }) : div().flex_1().child(panelText(this.state ? "No changed files to commit" : "", t.muted, size)))
      .when(this.git?.count > files.length && files.length >= 300,
        el => el.child(panelText("Showing the first 300 changed files.", t.muted, size)))
      .child(panelText("Commits the selected working-tree files only. Other staged files stay staged. No push.", t.muted, size))
      .child(div().flex_none().mx(12).px(7).border_1().border_color(t.border).rounded(4)
        .child(Textarea.new(this.message).h(size(81)).text_size(size(12)).disabled(this.busy ?? false)))
      .child(this.status(t, size))
      .child(this.footer(t, size, "Commit", this.selected.size > 0 && msg.length > 0, (_e, cx) => {
        this.run({ paths: [...this.selected], message: msg }, "Committed selected files", cx);
      }));
  }
}
