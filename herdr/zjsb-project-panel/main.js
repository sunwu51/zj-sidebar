import { View, div } from "gpui-kit";
import { h_flex, Scrollbar, v_flex, v_virtual_list } from "gpui-base";
import { checking, exec, focused, layout, layoutOptions, panes, props, run, shared, spaces, theme, window } from "herdr";
import { parseGit, parseSessions, projectSidebarLocation, projectSidebarVisible, projectSize,
  withWorktreeStats } from "./data.js";
import { DiffView, GitCompareLocal, GitLog, GitMenu, openDiff, openGitLog } from "./git-ui.js";
import { BranchMenu, CommitDialog, GitActionDialog, openBranchMenu, openGitAction } from "./git-actions-ui.js";
import { button, GIT_CHANGED, helperPath, label, MOD, oneLine, pathLabel, SESSIONS_CHANGED, shortError } from "./ui.js";
import { openRecentSessions, RecentSessions } from "./sessions-ui.js";

const GIT_INTERVAL = 6000;
const SESSIONS_INTERVAL = 20000;
const ROW_HEIGHT = 30;
const READ_STATUS = ["--no-optional-locks", "-c", "core.fsmonitor=false", "status",
  "--porcelain=v2", "--branch", "-z", "--no-renames", "--untracked-files=all"];

function rowsFor(cache) {
  const { git, history } = cache ?? {};
  const rows = [{ key: "changes", kind: "section", title: "Changes", count: git?.data?.count }];
  if (git?.data) {
    for (const f of git.data.files) rows.push({ key: "f:" + f.path, kind: "file", ...f });
    if (!git.data.count) rows.push({ key: "clean", text: "Working tree clean" });
    if (git.data.count > git.data.files.length) rows.push({ key: "more", text: "Showing the first 300 changes" });
  } else {
    rows.push({ key: "git-info", text: git?.note ?? "Checking Git status…", detail: git?.error });
  }
  rows.push({ key: "sessions", kind: "section", title: "Agent sessions", count: history?.data?.length });
  if (history?.data?.length) {
    for (const session of history.data) rows.push({ key: session.kind + ":" + session.id, kind: "session", session });
  } else {
    rows.push({ key: "session-info", text: history?.error ? "Couldn’t read session history" :
      history ? "No sessions for this folder" : "Loading history…", detail: history?.error });
  }
  return rows;
}

export default class ProjectPanel extends View {
  init(_props, cx) {
    const p = props();
    if (p?.view === "floating-shell-title") {
      this.view = { render: () => {
        const t = theme();
        return h_flex().size_full().px(10).gap(8).items_center()
          .child(label("Shell", t.foreground).flex_none())
          .child(pathLabel(p.cwd, t.muted).flex_1().min_w(0))
          .child(button("close-shell", "Close", t, px => px, () => run("terminal.kill", { terminal: p.address }))
            .on_mouse_down("left", (_event, cx) => cx.stop_propagation()));
      } };
      return;
    }
    if (p?.view === "git-log") {
      this.view = new GitLog(p, cx);
      return;
    }
    if (p?.view === "diff") {
      this.view = new DiffView(p, cx);
      return;
    }
    if (p?.view === "git-menu") {
      this.view = new GitMenu(p);
      return;
    }
    if (p?.view === "git-compare-local") { this.view = new GitCompareLocal(p, cx); return; }
    if (p?.view === "branch-menu") { this.view = new BranchMenu(p); return; }
    if (p?.view === "git-action") { this.view = new GitActionDialog(p, cx); return; }
    if (p?.view === "commit-worktree") { this.view = new CommitDialog(p, cx); return; }
    if (p?.view === "recent-sessions") {
      this.view = new RecentSessions(p, cx);
      return;
    }
    this.sidebar = p?.sidebar === true;
    this.caches = new Map();
    this.source = p?.pane;
    this.gitRevision = shared(GIT_CHANGED);
    this.sessionsRevision = shared(SESSIONS_CHANGED);
    if (!checking()) cx.timer.every(1000, cx => this.refresh(cx));
  }

  location() {
    if (this.sidebar) {
      if (!projectSidebarVisible(layout())) return null;
      return this.lastSidebarLocation = projectSidebarLocation(focused(), panes(), spaces(), this.lastSidebarLocation);
    }
    const active = focused();
    if (!active || (this.ownerTab && this.ownerTab !== active.tab)) return null;
    const layer = panes().filter(pane => pane.tab === active.tab);
    if (!layer.some(pane => pane.mod === MOD)) return null;
    this.ownerTab ??= active.tab;
    const candidates = layer.filter(pane => pane.terminal);
    const selected = candidates.find(pane => pane.pane === active.pane);
    const terminal = selected ?? candidates.find(pane => pane.pane === this.source) ?? candidates[0];
    if (terminal) this.source = terminal.pane;
    const space = spaces().find(space => space.id === active.space);
    const cwd = terminal?.cwd || active.cwd || space?.folder;
    if (!cwd || !space) return null;
    return { key: JSON.stringify([space.id, cwd]), cwd, on: space.machine, space: space.id };
  }

  // Each folder has its own snapshot. Async replies can't replace the visible
  // state of another folder, and changing focus doesn't wait for old commands.
  cache(location) {
    let cache = this.caches.get(location.key);
    if (!cache) {
      if (this.caches.size >= 6) this.caches.delete(this.caches.keys().next().value);
      cache = { ...location, next: {}, pending: new Set(), rows: rowsFor(null) };
      this.caches.set(location.key, cache);
    }
    return cache;
  }

  refresh(cx, force = false, location = this.location()) {
    if (checking() || !location) return;
    for (const [key, stamp, part] of [["gitRevision", GIT_CHANGED, "git"], ["sessionsRevision", SESSIONS_CHANGED, "history"]]) {
      const next = shared(stamp);
      if (this[key] === next) continue;
      this[key] = next;
      for (const cache of this.caches.values()) cache.next[part] = 0;
    }
    const cache = this.cache(location);
    const win = window();
    const paused = !force && (win?.active === false || win?.visible === false);
    this.load(cx, cache, "git", GIT_INTERVAL, force, paused, async () => {
      const { code, stdout, stderr } = await exec("git", READ_STATUS, { cwd: cache.cwd, on: cache.on, timeout: 8000 });
      if (code === 0) {
        const data = parseGit(stdout);
        if (data.files.length) {
          try {
            const helper = helperPath(cache.on, props()?.helper);
            const files = data.files.map(({ path, code }) => [path, code === "??"]);
            const stats = await exec(helper, ["git-worktree-stats", cache.cwd, JSON.stringify(files)],
              { cwd: cache.cwd, on: cache.on, timeout: 4000 });
            if (stats.code === 0) data.files = withWorktreeStats(data.files, JSON.parse(stats.stdout));
          } catch {
            // Keep the file list usable even when numstat times out or the remote helper is older.
          }
        }
        return { data };
      }
      if (stderr.includes("not a git repository")) return { note: "Not a Git repository" };
      return { note: "Couldn’t read Git status", error: shortError(stderr || `Git exited with ${code}`) };
    });
    this.load(cx, cache, "history", SESSIONS_INTERVAL, force, paused, async () => {
      const helper = helperPath(cache.on, props()?.helper);
      const opts = { cwd: cache.cwd, on: cache.on, timeout: 8000 };
      const { code, stdout, stderr } = await exec(helper, ["recent", "40", cache.cwd], opts);
      if (code !== 0) return { error: shortError(stderr || `Helper exited with ${code}`) };
      return { data: parseSessions(stdout) };
    });
  }

  load(cx, cache, part, interval, force, paused, read) {
    if (cache.pending.has(part) || (!force &&
        (Date.now() < (cache.next[part] ?? 0) || (cache[part] && paused)))) return;
    cache.pending.add(part);
    const started = Date.now();
    const stamp = part === "git" ? GIT_CHANGED : SESSIONS_CHANGED;
    const revision = shared(stamp);
    cx.spawn(async cx => {
      let result;
      try {
        result = await read();
      } catch (error) {
        result = { note: part === "git" ? "Couldn’t read Git status" : undefined, error: shortError(error) };
      }
      cache.pending.delete(part);
      if (shared(stamp) !== revision) {
        cache.next[part] = 0;
        return; // A completed write invalidated this in-flight read.
      }
      // Slow repositories shouldn't immediately trigger another scan.
      cache.next[part] = Date.now() + Math.max(interval, 4 * (Date.now() - started));
      if (JSON.stringify(result) === JSON.stringify(cache[part])) return;
      cache[part] = result;
      cache.rows = rowsFor(cache);
      if (this.location()?.key === cache.key) cx.notify();
    });
  }

  select(cache, key) {
    if (!cache || this.location()?.key !== cache.key) return;
    if (key.startsWith("f:")) {
      const files = cache.git?.data?.files ?? [];
      const file = files.find(f => "f:" + f.path === key);
      if (file) openDiff(this.gitContext(cache), file.path, files);
      return;
    }
    const session = cache.history?.data?.find(s => s.kind + ":" + s.id === key);
    if (!session) return;
    this.openRecent(session);
  }

  gitContext(cache) {
    const helper = props()?.helper;
    return { cwd: cache.cwd, on: cache.on, ...(helper ? { helper } : {}) };
  }

  openLog(cache) {
    if (!cache || this.location()?.key !== cache.key) return;
    openGitLog(this.gitContext(cache));
  }

  openRecent(session) {
    const location = this.location();
    const space = spaces().find(s => s.active);
    const { codex, claude, helper } = props() ?? {};
    openRecentSessions({
      on: location ? location.on : space?.machine ?? null,
      ...(location?.cwd ? { cwd: location.cwd } : {}),
      ...(space?.id ? { space: location?.space ?? space.id } : {}),
      ...(helper ? { helper } : {}), ...(codex ? { codex } : {}), ...(claude ? { claude } : {}),
      ...(session ? { session } : {}),
    });
  }

  row(row, t, size) {
    const base = () => h_flex().id(row.key).h(size(ROW_HEIGHT)).w_full().px(12).gap(8).items_center();
    if (row.kind === "section") return base().bg(t.raised).text_size(size(11)).font_semibold()
      .child(div().flex_1().child(row.title)).child(label(row.count == null ? "" : String(row.count), t.muted));
    if (row.kind === "file") {
      const color = row.code.includes("U") ? t.blocked : row.code.includes("D") ? t.ansi1 :
        row.code === "??" || row.code.includes("A") ? t.ansi2 : t.accent;
      const [added, removed] = row.stats ?? [];
      return base().cursor_pointer().hover(el => el.bg(t.hover))
        .child(div().w(size(25)).flex_none().text_size(size(10)).text_color(color).child(row.code.replaceAll(".", "·")))
        .child(pathLabel(row.path, t.foreground).flex_1().min_w(0))
        .when(Boolean(added), el => el.child(label("+" + added, t.ansi2).flex_none().text_size(size(10))))
        .when(Boolean(removed), el => el.child(label("−" + removed, t.ansi1).flex_none().text_size(size(10))))
        .when(!added && !removed, el => el.child(label(row.binary ? "Binary" : row.stats ? "±0" : "Diff ↗", t.muted)
          .flex_none().text_size(size(10))));
    }
    if (row.kind === "session") {
      const session = row.session;
      return base().cursor_pointer().hover(el => el.bg(t.hover))
        .child(div().w(size(48)).flex_none().text_size(size(10)).text_color(t.accent).child(session.kind === "codex" ? "Codex" : "Claude"))
        .child(label(oneLine(session.title), t.foreground).flex_1().min_w(0))
        .child(label("⋯", t.muted).flex_none());
    }
    return base().child(label(row.detail ? row.text + " · " + row.detail : row.text, t.muted).flex_1().min_w(0));
  }

  render(cx) {
    if (this.view) return this.view.render(cx);
    const location = this.location();
    if (location) this.refresh(cx, false, location);
    const t = theme(), size = projectSize(layoutOptions()), cache = location && this.caches.get(location.key);
    const git = cache?.git?.data;
    const ref = git?.branch === "(detached)" ? git.oid?.slice(0, 8) : git?.branch;
    const delta = [git?.ahead ? `↑${git.ahead}` : "", git?.behind ? `↓${git.behind}` : ""].filter(Boolean).join(" ");
    const rows = cache?.rows ?? [];
    return v_flex().id(MOD).size_full().min_h(0).min_w(0).overflow_hidden()
      .when(!this.sidebar, el => el.bg(t.surface))
      .text_size(size(12)).text_color(t.foreground)
      .child(h_flex().h(size(this.sidebar ? 32 : 42)).flex_none().px(12).gap(8).items_center()
        .when(!this.sidebar, el => el.border_b(1).border_color(t.border))
        .child(div().flex_1().font_medium().truncate().child("Git + Sessions"))
        .when(Boolean(location), el => el.child(button("open-git-log", "Git Log", t, size, () => this.openLog(cache))))
        .child(button("open-recent", "Recent", t, size, () => this.openRecent()))
        .child(button("refresh", "Refresh", t, size, (_event, cx) => this.refresh(cx, true))))
      .child(v_flex().flex_none().px(12).py(6).gap(3)
        .child(label(location?.cwd ?? (this.sidebar ? "Open a terminal or project space" : "Open beside a terminal to see its folder"), t.muted).text_size(size(11)))
        .child(ref ? h_flex().gap(8).items_center()
          .child(button("open-branch-menu", ref + "  ▾", t, size, () => {
            if (this.location()?.key === cache.key) openBranchMenu(this.gitContext(cache), git, size);
          }).max_w(size(180)).truncate())
          .child(label(delta, t.muted).flex_1().min_w(0))
          .when(git.files.length > 0, el => el.child(button("open-commit-worktree", "Commit…", t, size, () => {
            if (this.location()?.key === cache.key) openGitAction(this.gitContext(cache), "commit", null, git.branch);
          }))) : div()))
      .child(div().relative().flex_1().min_h(0).w_full()
        .child(v_virtual_list("project-rows", rows.length, size(ROW_HEIGHT), i => rows[i].key,
          range => rows.slice(range.start, range.end).map(row => this.row(row, t, size)))
          .on_item_click(key => this.select(cache, key)).size_full())
        .child(Scrollbar.vertical("project-rows").viewport_from_layout().absolute().inset_0()));
  }
}
