import { div } from "gpui-kit";
import { h_flex, Input, InputState, Popover, Scrollbar, ScrollHandle, VirtualListScrollHandle, v_flex, v_virtual_list } from "gpui-base";
import { checking, closeOverlay, layoutOptions, notify, openOverlay, settings, shared, theme } from "herdr";
import { changeStarts, diffChangeDestination, projectSize, withoutBranch } from "./data.js";
import { columnAtUtf16, diffBackgrounds, diffMatches, diffRowAt, diffRowPitch, diffRowTint, diffSyntaxRuns, dragDiffSelection,
  selectedDiffText, selectedRange, selectionUnit, utf16AtColumn } from "./diff-data.js";

import { button, GIT_CHANGED, label, list, MOD, navButton, oneLine, pathLabel, query, shortError } from "./ui.js";
import { openGitAction } from "./git-actions-ui.js";

export function openDiff(context, path, files, sha, withLocal = false) {
  openOverlay({ mod: MOD, kind: "dialog", width: 0.94, height: 0.88,
    props: { ...context, view: "diff", path, paths: files.map(file => file.path),
      ...(sha ? { sha } : {}), ...(withLocal ? { withLocal } : {}) } });
}

export function openGitLog(context) {
  openOverlay({ mod: MOD, kind: "dialog", width: 0.94, height: 0.88,
    props: { ...context, view: "git-log" } });
}

function openCompareLocal(context, commit) {
  openOverlay({ mod: MOD, kind: "dialog", width: 0.77, height: 0.74,
    props: { ...context, view: "git-compare-local", commit } });
}

const section = (title, t, size) => div().h(size(29)).flex_none().px(12).flex().items_center().bg(t.raised)
  .text_size(size(11)).font_semibold().text_color(t.muted).child(title);
const message = (text, t, size) => div().px(12).py(8).text_size(size(12)).text_color(t.muted).child(text);
const displayPath = (path, t) => pathLabel(path, t.foreground).flex_1().min_w(0);
const mono = () => settings().font_family || "Menlo";
const GRAPH_CELL = 8;
const LANES = ["ansi4", "ansi2", "ansi5", "ansi3", "ansi6", "ansi1", "ansi12", "ansi10"];

export class GitMenu {
  constructor(spec) { this.spec = spec; }

  render() {
    const t = theme(), size = projectSize(layoutOptions()), { cwd, on, helper, commit, file, files, overlay } = this.spec;
    const context = { cwd, on, ...(helper ? { helper } : {}) };
    const act = (id, text, perform) => navButton(id, text, t, size, true, (_e, cx) => {
      closeOverlay(overlay);
      perform(cx);
    }).w_full();
    const copy = (id, title, value) => act(id, "Copy " + title, cx => {
      cx.write_to_clipboard(value);
      notify({ title: "Copied " + title });
    });
    return v_flex().size_full().p(6).gap(4).bg(t.surface)
      .child((file ? pathLabel(file, t.muted) : label(oneLine(commit.subject || commit.short), t.muted))
        .px(6).text_size(size(11)))
      .children(file ? [
        copy("copy-file-path", "path", file),
        act("file-history", "File history", () => openGitLog({ ...context, historyPath: file })),
        act("compare-with-local", "Compare with local", () => openDiff(context, file, files, commit.sha, true)),
      ] : [
        act("compare-commit-local", "Compare with Local", () => openCompareLocal(context, commit)),
        act("reset-to-commit", "Reset Current Branch to Here…", () => openGitAction(context, "reset", commit.sha)),
        act("checkout-commit", "Checkout Revision…", () => openGitAction(context, "checkout-revision", commit.sha)),
        act("branch-from-commit", "New Branch…", () => openGitAction(context, "new-branch", commit.sha)),
        act("tag-commit", "New Tag…", () => openGitAction(context, "tag", commit.sha)),
        act("cherry-pick-commit", "Cherry-Pick…", () => openGitAction(context, "cherry-pick", commit.sha)),
        act("revert-commit", "Revert Commit…", () => openGitAction(context, "revert", commit.sha)),
        copy("copy-commit-sha", "SHA", commit.sha),
        copy("copy-commit-subject", "subject", commit.subject),
      ]);
  }
}

export class GitCompareLocal {
  constructor(spec, cx) {
    this.spec = spec;
    if (!checking()) cx.spawn(async cx => {
      try {
        this.result = await query(spec, "git-compare-local", spec.commit.sha);
      } catch (error) {
        this.error = shortError(error);
      } finally {
        cx.notify();
      }
    });
  }

  render() {
    const t = theme(), size = projectSize(layoutOptions()), { commit, overlay } = this.spec;
    if (!commit) return div();
    const files = this.result?.files ?? [];
    return v_flex().size_full().min_h(0).overflow_hidden().bg(t.surface).text_color(t.foreground).text_size(size(12))
      .child(h_flex().h(size(43)).flex_none().px(12).gap(8).items_center().border_b(1).border_color(t.border)
        .child(div().font_semibold().child("Compare with Local"))
        .child(displayPath(this.result?.root ?? this.spec.cwd ?? "", t))
        .child(button("close-compare-local", "Close", t, size, () => closeOverlay(overlay))))
      .child(section(commit.short + " → Working tree", t, size))
      .child(message(oneLine(commit.subject ?? ""), t, size))
      .child(section("Tracked differences" + (this.result ? "  ·  " + this.result.count : ""), t, size))
      .child(files.length ? list("compare-local-files", files, size(31), file => file.path,
        file => h_flex().h(size(31)).w_full().px(12).gap(8).items_center().cursor_pointer().hover(row => row.bg(t.hover))
          .child(label(file.code, file.code === "D" ? t.ansi1 : file.code === "A" ? t.ansi2 : t.accent).w(size(18)).flex_none())
          .child(displayPath(file.path, t))
          .child(label(file.stats ? `+${file.stats[0]}  −${file.stats[1]}` : "Binary", t.muted).text_size(size(10))),
        path => {
          if (files.some(file => file.path === path)) {
            const { on, helper } = this.spec;
            openDiff({ cwd: this.result.root, on, ...(helper ? { helper } : {}) }, path, files, commit.sha, true);
          }
        }) : message(this.error || (this.result ? "No tracked differences from the working tree" : "Reading differences…"), t, size))
      .when(this.result?.count > files.length, el => el.child(message("Showing the first 500 files", t, size)));
  }
}

export class GitLog {
  constructor(spec, cx) {
    this.spec = spec;
    this.limit = 200;
    this.rows = [];
    this.scope = { id: "", name: "All branches" };
    this.search = "";
    this.searchSeq = 0;
    this.gitRevision = shared(GIT_CHANGED);
    this.input = InputState.new({ placeholder: spec.historyPath
      ? "Commit message or author:… & msg:… & hash:…"
      : "Commit message or author:… & file:… & msg:… & hash:…" });
    this.input.on("change", (_e, cx) => {
      const pending = ++this.searchSeq;
      cx.timer.after(300, cx => { if (pending === this.searchSeq) this.applySearch(cx); });
    });
    this.input.on("submit", (_e, cx) => this.applySearch(cx));
    this.branchInput = InputState.new({ placeholder: "Find a local or remote branch…" });
    this.branchInput.on("change", (_e, cx) => cx.notify());
    this.branchInput.on("submit", (_e, cx) => this.chooseBranch(this.branchChoices()[0], cx));
    if (!checking()) {
      this.load(cx);
      this.loadBranches(cx);
    }
  }

  applySearch(cx) {
    this.searchSeq++;
    const next = this.input.value().trim();
    if (next === this.search) return;
    this.search = next;
    this.limit = 200;
    this.load(cx);
  }

  addFilter(field) {
    const prefix = this.input.value().trimEnd();
    const next = (prefix ? prefix + " & " : "") + field + ":";
    this.input.set_value(next);
    this.input.set_selected_range({ start: next.length, end: next.length });
    this.input.focus();
  }

  chooseBranch(branch, cx) {
    if (!branch) return;
    this.branchOpen = false;
    this.scope = branch;
    this.limit = 200;
    this.searchSeq++;
    const query = withoutBranch(this.input.value());
    if (query !== this.input.value()) this.input.set_value(query);
    this.search = query.trim();
    this.load(cx);
  }

  loadBranches(cx) {
    if (this.loadingBranches) return;
    this.loadingBranches = true;
    this.branchError = null;
    cx.spawn(async cx => {
      try {
        this.branches = await query(this.spec, "git-branches");
      } catch (error) {
        this.branchError = shortError(error);
      } finally {
        this.loadingBranches = false;
        if (this.branchOpen) cx.notify();
      }
    });
  }

  branchChoices() {
    const filter = this.branchInput.value().toLowerCase().trim();
    const items = [
      { id: "", name: "All branches", group: "" },
      { id: "HEAD", name: this.branches?.current ? "Current · " + this.branches.current : "Current branch", group: "" },
      ...(this.branches?.items ?? []).map(b => ({ ...b, group: b.remote ? "Remote" : b.current ? "Current" : "Local" })),
    ];
    return filter ? items.filter(b => b.name.toLowerCase().includes(filter)) : items;
  }

  branchTrigger(t, size) {
    const effective = this.result?.scope;
    const title = effective && effective !== this.scope.id
      ? effective.replace(/^refs\/(heads|remotes)\//, "") : this.scope.name;
    const trigger = button("branch-scope-trigger", title + (this.branchOpen ? "  ▴" : "  ▾"), t, size)
      .max_w(235).truncate().accessibility_label("Filter branches");
    return Popover.new("git-log-branches").anchor("top_right").open(Boolean(this.branchOpen))
      .on_open_change((open, cx) => this.setBranchOpen(open, cx))
      .trigger(trigger).content(this.branchOpen ? this.branchesMenu(t, size) : div());
  }

  setBranchOpen(open, cx) {
    this.branchOpen = open;
    if (this.branchOpen) {
      this.branchInput.set_value("");
      this.loadBranches(cx);
      cx.timer.after(50, () => { if (this.branchOpen) this.branchInput.focus(); });
    }
    cx.notify();
  }

  branchesMenu(t, size) {
    const choices = this.branchChoices();
    const height = Math.min(306, 48 + Math.max(choices.length, 1) * 28 + (this.branchError ? 24 : 0));
    return v_flex().id("branch-scope-menu").w(size(330)).h(size(height)).min_h(0)
        .rounded(7).border_1().border_color(t.border).overflow_hidden().bg(t.popover)
        .on_key_down((event, cx) => {
          if (event.key === "escape") {
            this.branchOpen = false;
            cx.stop_propagation();
            cx.notify();
          }
        })
        .child(div().flex_none().p(7).child(div().px(6).rounded(4).border_1().border_color(t.border)
          .child(Input.new(this.branchInput).h(size(28)).text_size(size(11)))))
        .child(choices.length ? list("branch-scope-choices", choices, size(28), b => b.id || "@all",
          b => h_flex().id(b.id || "@all").w_full().h(size(28)).px(9).gap(8).items_center().cursor_pointer()
            .hover(row => row.bg(t.hover))
            .child(label(this.scope.id === b.id ? "✓" : " ", t.accent).w(size(15)).flex_none())
            .child(label(b.name, t.foreground).flex_1().min_w(0))
            .child(label(b.group, t.muted).text_size(size(10)).flex_none()),
          (key, cx) => this.chooseBranch(choices.find(b => (b.id || "@all") === key), cx)) :
          message(this.loadingBranches ? "Reading branches…" : "No matching branches", t, size))
        .when(Boolean(this.branchError), p => p.child(message(this.branchError, t, size)));
  }

  load(cx) {
    const key = JSON.stringify([this.scope.id, this.search]);
    if (key !== this.contextKey) {
      this.contextKey = key;
      this.result = null;
      this.rows = [];
      this.selected = this.detail = this.detailError = this.detailRequest = null;
    }
    this.pendingLog = { scope: this.scope.id, search: this.search, limit: this.limit };
    this.readLog(cx);
    cx.notify();
  }

  readLog(cx) {
    if (this.loading || !this.pendingLog) return;
    const request = this.pendingLog;
    this.pendingLog = null;
    this.loading = true;
    this.error = null;
    cx.spawn(async cx => {
      try {
        const file = this.spec.historyPath;
        const reply = await query(this.spec, "git-log", String(request.limit), request.scope, request.search,
          ...(file ? [file] : []));
        if (this.pendingLog) return;
        this.result = reply;
        this.rows = reply.entries;
        this.filtered = reply.filtered;
        const lanes = Math.max(0, ...this.rows.map(c => Math.max(c.node.length, c.link.length)));
        this.graphWidth = Math.max(26, lanes * GRAPH_CELL + 8);
        if (this.selected && !this.rows.some(row => row.sha === this.selected.sha)) {
          this.selected = this.detail = this.detailError = this.detailRequest = null;
        }
        if (!this.selected) this.select(this.rows[0]?.sha, cx);
      } catch (error) {
        if (!this.pendingLog) this.error = shortError(error);
      } finally {
        this.loading = false;
        this.readLog(cx);
        cx.notify();
      }
    });
  }

  select(sha, cx) {
    const selected = this.rows.find(row => row.sha === sha);
    if (!selected || this.selected?.sha === sha) return;
    this.selected = selected;
    this.detail = null;
    this.detailError = null;
    // The previous response must not overwrite the details of a newer click.
    const request = this.detailRequest = {};
    cx.spawn(async cx => {
      try {
        const detail = await query({ ...this.spec, cwd: this.result.root }, "git-commit", sha);
        if (this.detailRequest === request) this.detail = detail;
      } catch (error) {
        if (this.detailRequest === request) this.detailError = shortError(error);
      } finally {
        if (this.detailRequest === request) cx.notify();
      }
    });
    cx.notify();
  }

  graph(commit, t, size) {
    const line = cells => h_flex().h(size(19)).items_center().children(cells.map(([glyph, lane]) =>
      div().w(size(GRAPH_CELL)).flex_none().whitespace_nowrap()
        .text_color(t[LANES[lane % LANES.length]] || t.accent).child(glyph)));
    return v_flex().w(size(this.filtered ? 26 : this.graphWidth)).flex_none().font_family(mono()).text_size(size(12)).text_color(t.accent)
      .child(line(this.filtered ? [["●", commit.node.find(([glyph]) => glyph === "●")?.[1] ?? 0]] : commit.node))
      .child(line(this.filtered ? [] : commit.link));
  }

  commitRow(commit, t, size) {
    const preview = [commit.subject || "(no subject)", ...commit.refs].join("   •   ");
    return h_flex().id(commit.sha).h(size(38)).w_full().px(10).items_center().gap(7).cursor_pointer()
      .when(this.selected?.sha === commit.sha, el => el.bg(t.selected)).hover(el => el.bg(t.hover))
      .child(this.graph(commit, t, size))
      .child(v_flex().flex_1().min_w(0).gap(2)
        .child(label(oneLine(preview), t.foreground))
        .child(label([commit.short, commit.author, commit.date].join("   ·   "), t.muted).text_size(size(10))));
  }

  gitContext() {
    const { on, helper } = this.spec;
    return { cwd: this.result.root, on, ...(helper ? { helper } : {}) };
  }

  openMenu(commit, at, file, files) {
    if (!commit || !this.result?.root) return;
    const { sha, short, subject } = commit;
    openOverlay({ mod: MOD, kind: "popup", at, width: this.size(file ? 226 : 278), height: this.size(file ? 126 : 313),
      props: { ...this.gitContext(), view: "git-menu", commit: { sha, short, subject },
        ...(file ? { file, files: files.map(({ path }) => ({ path })) } : {}) } });
  }

  renderDetail(t, size) {
    const selected = this.selected, detail = this.detail;
    if (!selected) return v_flex().h_full().flex_1().min_w(0).child(message("Select a commit to see its files", t, size));
    const files = detail?.files ?? [];
    return v_flex().h_full().flex_1().min_w(0).min_h(0)
      .child(v_flex().flex_none().px(12).py(9).gap(4)
        .child(label(selected.subject || "(no subject)", t.foreground).font_semibold())
        .child(label([selected.short, selected.author, selected.date].join("   ·   "), t.muted).text_size(size(11)))
        .child(label(selected.refs.join("   ·   "), t.accent).text_size(size(11))))
      .when(Boolean(detail?.message && detail.message !== selected.subject), el =>
        el.child(div().max_h(size(126)).overflow_y_scrollbar().px(12).pb(8).text_size(size(11))
          .text_color(t.muted).child(detail.message)))
      .child(section(`Changed files${detail ? "   ·   " + detail.count : ""}`, t, size))
      .child(this.detailError ? message(this.detailError, t, size) :
        !detail ? message("Reading commit…", t, size) :
        !files.length ? message("No changes against the first parent", t, size) :
        list(`commit-files-${selected.sha}`, files, size(29), f => f.path, f =>
          h_flex().id(f.path).w_full().h(size(29)).px(12).gap(8).items_center().cursor_pointer().hover(el => el.bg(t.hover))
            .child(label(f.code, f.code === "D" ? t.ansi1 : f.code === "A" ? t.ansi2 : t.accent).w(18).flex_none())
            .child(displayPath(f.path, t))
            .child(label(f.stats ? `+${f.stats[0]}  −${f.stats[1]}` : "", t.muted).text_size(size(10))),
          path => {
            if (files.some(file => file.path === path)) {
              openDiff(this.gitContext(), path, files, selected.sha);
            }
          }, (path, at) => {
            if (files.some(file => file.path === path)) this.openMenu(selected, at, path, files);
          }))
      .when(detail?.count > files.length, el => el.child(message("Showing the first 500 changed files", t, size)));
  }

  render(cx) {
    const revision = shared(GIT_CHANGED);
    if (!checking() && revision !== this.gitRevision) {
      this.gitRevision = revision;
      this.loadBranches(cx);
      this.load(cx);
    }
    const t = theme(), size = this.size = projectSize(layoutOptions()), rows = this.rows, { overlay, historyPath } = this.spec;
    const reload = (_event, cx) => { this.loadBranches(cx); this.load(cx); };
    return v_flex().id("git-log-view").size_full().min_h(0).overflow_hidden().bg(t.surface)
      .text_size(size(12)).text_color(t.foreground)
      .child(h_flex().h(size(44)).flex_none().px(12).gap(10).items_center().border_b(1).border_color(t.border)
        .child(div().font_semibold().child(historyPath ? "File history" : "Git Log"))
        .child(displayPath(historyPath ?? this.result?.root ?? this.spec.cwd ?? "", t))
        .child(this.branchTrigger(t, size))
        .child(button("reload-log", "Refresh", t, size, reload))
        .when(Boolean(overlay), el => el.child(button("close-git-log", "Close", t, size, () => closeOverlay(overlay)))))
      .child(h_flex().flex_1().min_h(0).items_stretch()
        .child(v_flex().h_full().flex_1().min_w(0).min_h(0).border_r(1).border_color(t.border)
          .child(v_flex().flex_none().p(7).gap(5)
            .child(h_flex().gap(6).items_center()
              .child(div().flex_1().min_w(0).px(7).border_1().border_color(t.border).rounded(5)
                .child(Input.new(this.input).h(size(28)).text_size(size(11))))
              .child(button("apply-history-search", "Search", t, size, (_e, cx) => this.applySearch(cx))))
            .child(h_flex().items_center().gap(5)
              .children([["Author", "author"], ["File", "file"], ["Message", "msg"], ["SHA", "hash"]]
                .filter(([, field]) => !historyPath || field !== "file")
                .map(([name, field]) => button("add-" + field, name, t, size, () => this.addFilter(field))))
              .child(div().flex_1())
              .when(Boolean(this.search), el => el.child(button("clear-history-search", "Clear", t, size, (_e, cx) => {
                this.input.set_value("");
                this.applySearch(cx);
              })))))
          .child(section(`Commits   ·   ${rows.length} loaded${this.loading ? "   ·   Loading…" : ""}`, t, size))
          .child(rows.length ?
            list("commit-log-rows", rows, size(38), c => c.sha, c => this.commitRow(c, t, size),
              (sha, cx) => this.select(sha, cx), (sha, at) => this.openMenu(rows.find(row => row.sha === sha), at)) :
            message(this.error || (this.loading ? "Reading Git history…" :
              this.search ? "No matching commits" : "No commits yet"), t, size))
          .when(Boolean(this.error && rows.length), el => el.child(message(this.error, t, size)))
          .when(Boolean(this.result?.more), el => el.child(h_flex().flex_none().px(10).py(6)
            .child(this.limit >= 1000 ? label("Showing the newest 1,000 commits", t.muted) :
              button("more-commits", "Load older commits", t, size, (_e, cx) => {
                if (this.loading) return;
                this.limit = Math.min(1000, this.limit + 200);
                this.load(cx);
              })))))
        .child(this.renderDetail(t, size)));
  }
}

const DIFF_HEIGHT = 21;
const DIFF_FONT = 11;
const DIFF_HEADER = 30;
const DIFF_SCROLLBAR = 12;
const DIFF_PADDING = 7;
const DIFF_NUMBERS = 43;
const DIFF_GAP = 8;
const DIFF_GUTTER = DIFF_PADDING + DIFF_NUMBERS + DIFF_GAP;
const FONT_SAMPLE = "0".repeat(48);
const TOKENS = { k: "ansi5", s: "ansi2", c: "muted", n: "ansi6", t: "ansi3", f: "ansi4" };
const textRun = (text, color) => div().flex_none().whitespace_nowrap().text_color(color).child(text);
function codeLine(text, spans, hits, selection, activeHit, t, cellWidth) {
  return h_flex().relative().flex_none().whitespace_nowrap()
    .children(diffBackgrounds(text, hits, selection).map(([start, end, index]) =>
      div().absolute().top(0).bottom(0).left(start * cellWidth).w((end - start) * cellWidth)
        .bg(index == null ? t.selection : index === activeHit ? t.accent + "69" : t.ansi3 + "39")))
    .children(diffSyntaxRuns(text, spans).map(([part, kind]) => textRun(part, t[TOKENS[kind]] || t.foreground)));
}

function side([number, text, kind, spans], current, hits, selection, activeHit, t, size, tint, pitch, cellWidth) {
  const change = kind === "removed" ? t.ansi1 : kind === "added" ? t.ansi2 : null;
  return h_flex().w_full().h(pitch).relative()
    .gap(size(DIFF_GAP)).px(size(DIFF_PADDING)).items_center().whitespace_nowrap()
    .when(Boolean(change), el => el.bg(change.slice(0, 7) + tint)
      .child(div().absolute().left(0).top(0).bottom(0).w(3).bg(change)))
    .when(current, el => el.border_t(1).border_color(t.accent))
    .child(div().flex_none().w(size(DIFF_NUMBERS)).text_right().text_color(change || (current ? t.accent : t.dim))
      .child(number == null ? "" : String(number)))
    .child(codeLine(text, spans, hits, selection, activeHit, t, cellWidth));
}

export class DiffView {
  constructor(spec, cx) {
    this.spec = spec;
    this.paths = Array.isArray(spec.paths) && spec.paths.includes(spec.path) ? spec.paths : [spec.path];
    this.file = this.paths.indexOf(spec.path);
    this.fileVersion = 0;
    this.changes = [];
    this.change = -1;
    this.pendingLanding = null;
    this.size = projectSize();
    this.rowPitch = DIFF_HEIGHT;
    this.cellWidth = DIFF_FONT * 0.61;
    this.findOpen = false;
    this.findText = "";
    this.findSide = null;
    this.findQueries = new Map();
    this.matches = diffMatches([], "");
    this.hit = -1;
    if (checking()) return;
    this.vertical = VirtualListScrollHandle.new();
    this.focus = cx.focus_handle();
    this.findInput = InputState.new({ placeholder: "Find text on either side…" });
    this.findInput.on("change", (_e, cx) => this.refreshFind(cx));
    this.findInput.on("submit", (e, cx) => this.stepFind(e.shift ? -1 : 1, cx));
    if (spec.overlay) cx.timer.after(40, () => { if (!this.findOpen) this.focus.focus(); });
    this.load(cx);
  }

  load(cx, fromEnd = false) {
    const { sha, withLocal } = this.spec, path = this.paths[this.file];
    this.loading = true;
    this.result = this.error = null;
    this.changes = [];
    this.change = -1;
    this.pendingLanding = null;
    this.selection = this.dragging = null;
    this.matches = diffMatches([], "");
    this.hit = -1;
    this.fileVersion++;
    for (const handle of this.horizontal ?? []) handle.release();
    this.horizontal = [ScrollHandle.new(), ScrollHandle.new()];
    cx.spawn(async cx => {
      try {
        const args = sha ? [path, sha, ...(withLocal ? ["--local"] : [])] : [path];
        this.result = await query(this.spec, "git-diff", ...args);
        this.changes = changeStarts(this.result.rows);
        this.change = this.changes.length ? (fromEnd ? this.changes.length - 1 : 0) : -1;
        if (this.result.rows.length) this.pendingLanding = this.changes[this.change] ?? 0;
        // Keep the query without letting a search hit override change navigation.
        if (this.findOpen) this.refreshFind(cx, true, false);
      } catch (error) {
        this.error = shortError(error);
      } finally {
        this.loading = false;
        cx.notify();
      }
    });
  }

  landFile(version, height, cx) {
    // Wait for the incoming viewport so the old list cannot consume the jump.
    if (!height || version !== this.fileVersion || this.pendingLanding == null) return;
    this.vertical.scroll_to_item(this.pendingLanding, "center");
    this.pendingLanding = null;
    cx.notify();
  }

  stepFile(direction, cx, fromEnd = false) {
    const next = this.file + direction;
    if (this.loading || next < 0 || next >= this.paths.length) return;
    this.file = next;
    this.load(cx, fromEnd);
    this.focus.focus();
    cx.notify();
  }

  stepChange(direction, cx) {
    if (this.loading) return;
    this.focus.focus();
    const top = this.pendingLanding ?? this.vertical.offset().y / this.rowPitch;
    const visible = this.pendingLanding == null ? this.vertical.viewport_size().height / this.rowPitch : 1;
    const next = diffChangeDestination(this.changes, this.change, top, visible, this.file, this.paths.length, direction);
    if (!next) return;
    if (next.file !== this.file) {
      this.stepFile(direction, cx, next.fromEnd);
      return;
    }
    this.change = next.change;
    const row = this.changes[this.change];
    if (this.pendingLanding == null) this.vertical.scroll_to_item(row, "center");
    else this.pendingLanding = row;
    cx.notify();
  }

  showFind(cx) {
    this.findOpen = true;
    cx.notify();
    cx.timer.after(30, () => { if (this.findOpen) this.findInput.focus(); });
  }

  closeFind(cx) {
    this.findOpen = false;
    this.findText = "";
    this.findSide = null;
    this.findQueries.clear();
    this.findInput.set_value("");
    this.matches = diffMatches([], "");
    this.hit = -1;
    this.focus.focus();
    cx.notify();
  }

  searchSide(side, cx) {
    if (this.findSide === side) return;
    this.findQueries.set(this.findSide, this.findInput.value());
    this.findSide = side;
    this.findInput.set_value(this.findQueries.get(side) ?? "");
    this.refreshFind(cx, true);
    this.findInput.focus();
  }

  refreshFind(cx, force = false, reveal = true) {
    const text = this.findOpen ? this.findInput.value() : "";
    if (!force && text === this.findText) return;
    this.findText = text;
    this.matches = diffMatches(this.result?.rows ?? [], text, { side: this.findSide });
    this.hit = -1;
    if (this.matches.hits.length && reveal) {
      const top = Math.floor(this.vertical.offset().y / this.rowPitch);
      const first = this.matches.hits.findIndex(hit => hit.row >= top);
      this.goToHit(Math.max(0, first), cx);
    } else {
      cx.notify();
    }
  }

  goToHit(index, cx) {
    this.hit = index;
    const hit = this.matches.hits[index];
    this.pendingLanding = null;
    this.vertical.scroll_to_item(hit.row, "center");
    this.horizontal[hit.side].scroll_to_item(1);
    cx.notify();
  }

  stepFind(direction, cx) {
    const hits = this.matches.hits;
    if (!hits.length) return;
    if (this.hit >= 0) {
      this.goToHit((this.hit + direction + hits.length) % hits.length, cx);
      return;
    }
    const top = Math.floor(this.vertical.offset().y / this.rowPitch);
    const next = direction > 0 ? hits.findIndex(hit => hit.row >= top) : hits.findLastIndex(hit => hit.row <= top);
    this.goToHit(next >= 0 ? next : direction > 0 ? 0 : hits.length - 1, cx);
  }

  selectionAt(index, local, mode, clamp) {
    const rows = this.result?.rows;
    if (!local || !rows?.length) return null;
    const zoom = settings().zoom || 1, scroll = this.horizontal[index];
    const offset = this.vertical.offset().y;
    const viewport = this.vertical.viewport_size().height;
    const y = local.y / zoom;
    const row = diffRowAt(y, offset, viewport, this.rowPitch, rows.length, clamp);
    if (row < 0) return null;
    const x = local.x / zoom + scroll.offset().x - this.size(DIFF_GUTTER);
    const pair = rows[row];
    const cell = Array.isArray(pair) ? pair[index] : null;
    if (!clamp && (!cell || cell[0] == null || x < 0)) return null;
    const text = cell?.[1] ?? "";
    return selectionUnit(text, { row, offset: utf16AtColumn(text, x / this.cellWidth, mode === "word") }, mode);
  }

  startSelection(index, e, cx) {
    const extending = e.modifiers?.shift && this.selection?.side === index;
    const mode = extending ? "char" : e.click_count >= 3 ? "line" : e.click_count === 2 ? "word" : "char";
    const target = this.selectionAt(index, e.local_position, mode, false);
    const anchor = extending ? this.selection.anchor : null;
    const origin = anchor ? { start: anchor, end: anchor } : target;
    this.dragging = target ? { side: index, origin, mode } : null;
    this.selection = target ? dragDiffSelection(index, origin, target) : null;
    this.focus.focus();
    cx.notify();
  }

  moveSelection(index, e, cx) {
    const drag = this.dragging;
    if (drag?.side !== index) return;
    const target = this.selectionAt(index, e.local_position, drag.mode, true);
    if (!target) return;
    const next = dragDiffSelection(index, drag.origin, target), old = this.selection;
    if (next.anchor.row !== old.anchor.row || next.anchor.offset !== old.anchor.offset ||
        next.end.row !== old.end.row || next.end.offset !== old.end.offset) {
      this.selection = next;
      cx.notify();
    }
  }

  canCopy() {
    const s = this.selection;
    return Boolean(s && (s.anchor.row !== s.end.row || s.anchor.offset !== s.end.offset));
  }

  copySelection(cx) {
    const text = selectedDiffText(this.result?.rows ?? [], this.selection);
    if (!text) return;
    cx.write_to_clipboard(text);
    notify({ title: "Copied diff selection" });
  }

  key(e, cx) {
    if (e.keystroke === "cmd-f" || e.keystroke === "ctrl-f") {
      this.showFind(cx);
    } else if ((e.keystroke === "cmd-c" || e.keystroke === "ctrl-c") && this.focus.is_focused() && this.canCopy()) {
      this.copySelection(cx);
    } else if (e.key === "escape" && this.findOpen) {
      this.closeFind(cx);
    } else if (this.focus.is_focused() && ["up", "down", "left", "right"].includes(e.keystroke)) {
      if (e.keystroke === "up" || e.keystroke === "down") this.stepChange(e.keystroke === "up" ? -1 : 1, cx);
      else this.stepFile(e.keystroke === "left" ? -1 : 1, cx);
    } else {
      return;
    }
    cx.stop_propagation();
  }

  findBar(t, size) {
    const count = this.matches.hits.length;
    return h_flex().flex_none().min_h(size(37)).px(12).py(4).items_center().gap(6).border_b(1).border_color(t.border).flex_wrap()
      .child(h_flex().gap(3).flex_none().children([["Both", null], ["Left", 0], ["Right", 1]].map(([title, side]) =>
        navButton("find-scope-" + title, title, t, size, true, (_e, cx) => this.searchSide(side, cx))
          .when(this.findSide === side, el => el.bg(t.selected).border_color(t.accent)))))
      .child(div().flex_1().min_w(0).px(7).border_1().border_color(t.border).rounded(5)
        .child(Input.new(this.findInput).h(size(27)).text_size(size(11))))
      .child(label(count ? (this.hit >= 0 ? (this.hit + 1) + "/" : "") + count + (this.matches.limited ? "+" : "")
        : this.findText ? "No matches" : "", t.muted).flex_none())
      .child(navButton("find-prev", "↑ Prev match", t, size, count > 0, (_e, cx) => this.stepFind(-1, cx)))
      .child(navButton("find-next", "↓ Next match", t, size, count > 0, (_e, cx) => this.stepFind(1, cx)))
      .child(button("close-find", "Done", t, size, (_e, cx) => this.closeFind(cx)));
  }

  toolbar(t, size) {
    const { file, paths, change, changes, loading } = this;
    const position = loading ? "Reading…" : change < 0 ? `${changes.length} change${changes.length === 1 ? "" : "s"}`
      : `Change ${change + 1}/${changes.length}`;
    return h_flex().flex_none().min_h(size(36)).px(12).py(4).gap(6).items_center().flex_wrap()
      .border_b(1).border_color(t.border)
      .child(navButton("diff-prev-change", "↑ Prev change", t, size,
        !loading && (changes.length > 0 || file > 0), (_e, cx) => this.stepChange(-1, cx)))
      .child(navButton("diff-next-change", "↓ Next change", t, size,
        !loading && (changes.length > 0 || file + 1 < paths.length), (_e, cx) => this.stepChange(1, cx)))
      .child(label(position, t.muted).text_size(size(11)).flex_none())
      .child(div().flex_1())
      .child(navButton("diff-prev-file", "← Prev file", t, size, !loading && file > 0, (_e, cx) => this.stepFile(-1, cx)))
      .child(label(`File ${file + 1}/${paths.length}`, t.muted).text_size(size(11)).flex_none())
      .child(navButton("diff-next-file", "Next file →", t, size, !loading && file + 1 < paths.length, (_e, cx) => this.stepFile(1, cx)));
  }

  resizeCode() {
    const size = projectSize(layoutOptions());
    const pitch = diffRowPitch(size(DIFF_HEIGHT), settings().zoom || 1);
    if (this.size !== size || this.rowPitch !== pitch) {
      // Native scroll offsets are in px. Keep the current row when its height changes.
      const top = Math.floor((this.vertical?.offset().y ?? 0) / this.rowPitch);
      this.size = size;
      this.rowPitch = pitch;
      this.cellWidth = size(DIFF_FONT) * 0.61;
      this.dragging = null;
      if (this.result?.rows.length && this.pendingLanding == null) {
        const hit = this.matches.hits[this.hit];
        this.vertical.scroll_to_item(hit?.row ?? top, hit ? "center" : "top");
      }
    }
    return size;
  }

  measureFont(t, size) {
    // Native text layout gives the terminal font's real advance; a small
    // overestimate per cell can otherwise leave long lines offscreen at EOF.
    return div().id("diff-font-sample").absolute().top(0).left(0).whitespace_nowrap()
      .text_color(t.surface + "00").child(FONT_SAMPLE)
      .on_size_change(({ width }, cx) => {
        const cell = width / FONT_SAMPLE.length / (settings().zoom || 1);
        if (size !== this.size || cell <= 0) return;
        if (Math.abs(cell - this.cellWidth) > 0.005) {
          this.cellWidth = cell;
          const hit = this.matches.hits[this.hit];
          if (hit) this.horizontal[hit.side].scroll_to_item(1);
          cx.notify();
        }
      });
  }

  column(index, title, rows, columns, t, size) {
    const vertical = index ? "diff-after-rows" : "diff-before-rows";
    const tint = diffRowTint(t.surface);
    const pitch = this.rowPitch;
    const version = this.fileVersion;
    // A fresh horizontal viewport for each file, but both lists share the
    // same vertical position so added/removed rows always align.
    const horizontal = `${vertical}-horizontal-${this.fileVersion}`;
    const width = Math.ceil(columns * this.cellWidth + size(82));
    const hit = this.matches.hits[this.hit];
    const text = hit?.side === index ? rows[hit.row][index][1] : null;
    return v_flex().flex_1().min_w(0).min_h(0).h_full().relative()
      .when(index === 0, el => el.border_r(1).border_color(t.border))
      .child(section(title, t, size).h(size(DIFF_HEADER)).border_b(1).border_color(t.border))
      .child(div().id(horizontal).flex_1().min_w(0).min_h(0).w_full().relative().overflow_x_scroll()
        .track_scroll(this.horizontal[index]).cursor_text()
        .when(index === 1, el => el.on_size_change(({ height }, cx) => this.landFile(version, height, cx)))
        .on_mouse_down("left", (e, cx) => this.startSelection(index, e, cx))
        .on_window_mouse_move((e, cx) => this.moveSelection(index, e, cx))
        .on_window_mouse_up("left", (e, cx) => {
          this.moveSelection(index, e, cx);
          if (this.dragging?.side === index) this.dragging = null;
        })
        .child(div().w_full().min_w(width).h_full()
          // The vertical list handles the gesture first. Don't let its outer
          // single-axis viewport treat the same vertical wheel as horizontal.
          .on_scroll_wheel(({ delta, modifiers }, cx) => {
            if (!modifiers.shift && Math.abs(delta.y) > Math.abs(delta.x)) cx.stop_propagation();
          })
          .child(v_virtual_list(vertical, rows.length, pitch, i => String(i), range =>
            rows.slice(range.start, range.end).map((row, i) => {
              if (typeof row === "string") return div().w_full().h(pitch).px(10).bg(t.raised)
                .text_color(t.accent).truncate().child(index === 0 ? row : "");
              const rowIndex = range.start + i;
              return side(row[index], this.changes[this.change] === rowIndex,
                this.matches.byLine.get(rowIndex * 2 + index),
                selectedRange(this.selection, index, rowIndex, row[index][1].length), this.hit, t, size, tint, pitch, this.cellWidth);
            })).track_scroll(this.vertical).size_full()))
        // Reveal a direct child placed at the active match's horizontal offset.
        .when(text != null, el => el.child(div().absolute().top(0)
          .left(size(DIFF_GUTTER) + columnAtUtf16(text, hit.start) * this.cellWidth)
          .w(Math.min(120, Math.max(1, (columnAtUtf16(text, hit.end) - columnAtUtf16(text, hit.start)) * this.cellWidth + 8)))
          .h(0))))
      .child(div().h(DIFF_SCROLLBAR).w_full().flex_none().relative()
        .child(Scrollbar.horizontal(horizontal).mode("always").viewport_from_layout().absolute().inset_0()))
      .when(index === 1, el => el.child(Scrollbar.vertical(vertical).mode("always").viewport_from_layout()
        .absolute().top(size(DIFF_HEADER)).right(0).bottom(DIFF_SCROLLBAR).w(DIFF_SCROLLBAR)));
  }

  render() {
    const t = theme(), size = this.resizeCode(), { sha, withLocal, overlay } = this.spec, diff = this.result;
    const path = this.paths[this.file];
    const rows = diff?.rows ?? [];
    return v_flex().id("file-diff-view").size_full().min_h(0).overflow_hidden().bg(t.surface).text_color(t.foreground)
      .text_size(size(12))
      .when(Boolean(this.focus), el => el.track_focus(this.focus).on_key_down((e, cx) => this.key(e, cx)))
      .child(h_flex().h(size(43)).flex_none().px(12).gap(10).items_center().border_b(1).border_color(t.border)
        .child(div().font_semibold().child("Diff"))
        .child(displayPath(path ?? "", t))
        .when(Boolean(diff?.full), el => el.child(label("Full file", t.muted).text_size(size(11))))
        .when(Boolean(diff), el => el.child(label(`+${diff.added}`, t.ansi2)).child(label(`−${diff.removed}`, t.ansi1)))
        .when(this.canCopy(), el => el.child(button("copy-selection", "Copy selection", t, size, (_e, cx) => this.copySelection(cx))))
        .when(Boolean(this.findInput), el => el.child(button("find-diff", "Find", t, size, (_e, cx) => this.showFind(cx))))
        .child(button("close-diff", "Close", t, size, () => { if (overlay) closeOverlay(overlay); })))
      .child(this.toolbar(t, size))
      .when(this.findOpen, el => el.child(this.findBar(t, size)))
      .child(rows.length ?
        h_flex().flex_1().w_full().min_h(0).relative().items_stretch().font_family(mono()).text_size(size(DIFF_FONT))
          .child(this.column(0, withLocal ? sha.slice(0, 8) : sha ? "Before commit" : "HEAD", rows, diff.columns[0], t, size))
          .child(this.column(1, sha && !withLocal ? sha.slice(0, 8) : "Working tree", rows, diff.columns[1], t, size))
          .child(this.measureFont(t, size)) :
        message(this.error || (diff ? "No changes for this file" : "Reading file diff…"), t, size))
      .when(diff?.full === false, el => el.child(message("Large file · Showing changed hunks only", t, size)))
      .when(diff?.highlightLimited === true, el => el.child(message("Syntax colors omitted for this large diff", t, size)));
  }
}
