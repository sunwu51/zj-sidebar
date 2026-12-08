import { div } from "gpui-kit";
import { h_flex, Input, InputState, Scrollbar, v_flex, v_virtual_list } from "gpui-base";
import { checking, closeOverlay, exec, layoutOptions, notify, openOverlay, panes, run, setShared, shared, spaces, terminals, theme } from "herdr";
import { filterSessions, parseSessions, projectSize, resumeArgs, runningTarget, sessionDisplayPath, sessionKey } from "./data.js";
import { button, helperPath, label, MOD, oneLine, SESSIONS_CHANGED, shortError } from "./ui.js";

export function openRecentSessions(context) {
  const single = Boolean(context.session);
  openOverlay({ mod: MOD, kind: "dialog", width: single ? 0.52 : 0.76, height: single ? 0.32 : 0.76,
    props: { ...context, view: "recent-sessions" } });
}

function age(ms) {
  const minutes = Math.max(0, Math.floor((Date.now() - ms) / 60000));
  if (minutes < 1) return "now";
  if (minutes < 60) return minutes + "m ago";
  if (minutes < 1440) return Math.floor(minutes / 60) + "h ago";
  return Math.floor(minutes / 1440) + "d ago";
}

const hint = (text, color, size) => div().px(12).py(7).text_size(size(11)).text_color(color).child(text);
const input = (state, size) => div().flex_1().min_w(0).px(8).border_1().rounded(5)
  .border_color(theme().border).child(Input.new(state).h(size(29)).text_size(size(12)));

export class RecentSessions {
  constructor(spec, cx) {
    this.spec = spec;
    this.rows = spec.session ? [spec.session] : [];
    this.visible = this.rows;
    this.selected = spec.session ? sessionKey(spec.session) : null;
    this.sessionsRevision = shared(SESSIONS_CHANGED);
    this.search = InputState.new({ placeholder: "Filter by title, project path, or agent…" });
    this.title = InputState.new({ placeholder: "Session title" });
    this.search.on("change", (_e, cx) => { this.refilter(); cx.notify(); });
    this.title.on("submit", (_e, cx) => this.save(cx));
    if (!checking() && !spec.session) {
      this.load(cx);
      cx.timer.after(40, () => { if (!this.editing) this.search.focus(); });
    }
  }

  options() {
    const { on, cwd } = this.spec;
    return { on, ...(cwd ? { cwd } : {}), timeout: 20000 };
  }

  load(cx) {
    if (this.loading || this.saving) return;
    this.loading = true;
    this.error = null;
    cx.spawn(async cx => {
      try {
        const { on, helper } = this.spec;
        const result = await exec(helperPath(on, helper), ["recent", "100"], this.options());
        if (result.code !== 0) throw new Error(result.stderr || "Could not read session history");
        this.rows = parseSessions(result.stdout);
        this.refilter();
      } catch (error) {
        this.error = shortError(error);
      } finally {
        this.loading = false;
        cx.notify();
      }
    });
    cx.notify();
  }

  refilter() {
    this.visible = filterSessions(this.rows, this.search.value());
    if (!this.visible.some(s => sessionKey(s) === this.selected)) {
      this.selected = this.visible.length ? sessionKey(this.visible[0]) : null;
    }
  }

  select(key, cx) {
    if (key === this.selected || this.saving) return;
    this.editing = null;
    this.editError = null;
    this.selected = key;
    cx.notify();
  }

  current() {
    return this.visible.find(s => sessionKey(s) === this.selected);
  }

  resume(cx) {
    const session = this.current(), { on, space, overlay } = this.spec;
    if (!session || this.editing || this.resuming) return;
    this.resuming = true;
    try {
      const argv = resumeArgs(session, this.spec);
      const target = runningTarget(argv, on ?? null, terminals(), panes());
      if (target) {
        run("pane.focus", { pane: target });
      } else {
        const destination = spaces().find(s => (space ? s.id === space : s.active) && s.machine === (on ?? null));
        if (!destination) throw new Error("Open a space on this session’s machine before resuming.");
        run("tab.new", { space: destination.id, folder: session.cwd, argv });
      }
      closeOverlay(overlay);
    } catch (error) {
      this.error = shortError(error);
      this.resuming = false;
      cx.notify();
    }
  }

  beginRename(cx) {
    const selected = this.current();
    if (!selected || this.loading || this.saving) return;
    this.editing = selected;
    this.editError = null;
    this.title.set_value(oneLine(selected.title));
    cx.notify();
    cx.timer.after(35, () => { if (this.editing === selected) this.title.focus(); });
  }

  cancelRename(cx) {
    if (this.saving) return;
    this.editing = this.editError = null;
    if (!this.spec.session) this.search.focus();
    cx.notify();
  }

  save(cx) {
    const entry = this.editing;
    if (!entry || this.saving) return;
    const title = this.title.value().trim();
    if (!title || /[\x00-\x1f\x7f-\x9f]/u.test(title)) {
      this.editError = "Enter a non-empty, single-line title.";
      cx.notify();
      return;
    }
    this.saving = true;
    this.editError = null;
    cx.spawn(async cx => {
      try {
        const { on, helper, codex } = this.spec;
        const args = ["rename", entry.kind, entry.cwd, entry.id, title, codex || "codex"];
        const result = await exec(helperPath(on, helper), args, this.options());
        if (result.code !== 0) throw new Error(result.stderr || "Could not rename the session");
        this.rows = this.rows.map(s => sessionKey(s) === sessionKey(entry) ? { ...s, title } : s);
        this.refilter();
        this.editing = null;
        if (!this.spec.session) this.search.focus();
        setShared(SESSIONS_CHANGED, Date.now());
        notify({ title: "Session renamed" });
      } catch (error) {
        this.editError = shortError(error);
      } finally {
        this.saving = false;
        cx.notify();
      }
    });
    cx.notify();
  }

  row(session, t, size) {
    const { kind, title, cwd, updated_ms } = session;
    return h_flex().h(size(43)).w_full().px(12).gap(10).items_center().cursor_pointer()
      .when(this.selected === sessionKey(session), el => el.bg(t.selected)).hover(el => el.bg(t.hover))
      .child(label(kind === "claude" ? "Claude" : "Codex", kind === "claude" ? t.ansi3 : t.accent).w(size(48)).flex_none())
      .child(v_flex().flex_1().min_w(0).gap(2)
        .child(label(oneLine(title), t.foreground))
        .child(label(oneLine(sessionDisplayPath(cwd)), t.muted).text_size(size(10))))
      .child(label(age(updated_ms), t.muted).text_size(size(10)).flex_none());
  }

  render(cx) {
    const revision = shared(SESSIONS_CHANGED);
    if (revision !== this.sessionsRevision && !this.saving && !this.spec.session && !this.loading && !checking()) {
      this.sessionsRevision = revision;
      this.load(cx);
    }
    const t = theme(), size = projectSize(layoutOptions()), rows = this.visible, selected = this.current();
    const single = Boolean(this.spec.session);
    return v_flex().size_full().min_h(0).overflow_hidden().bg(t.surface).text_color(t.foreground).text_size(size(12))
      .child(h_flex().h(size(42)).flex_none().px(12).gap(8).items_center().border_b(1).border_color(t.border)
        .child(div().font_semibold().child(single ? "Agent session" : "Recent Sessions"))
        .child(label(this.spec.on ?? "This computer", t.muted).flex_1())
        .when(!single, el => el.child(button("refresh-sessions", "Refresh", t, size, (_e, cx) => this.load(cx))))
        .child(button("close-sessions", "Close", t, size, () => { if (!this.saving) closeOverlay(this.spec.overlay); })))
      .when(!single, el => el.child(h_flex().flex_none().px(12).py(8).gap(8).items_center()
        .child(input(this.search, size)).child(label(this.loading ? "Reading…" : rows.length + (rows.length === 1 ? " session" : " sessions"), t.muted))))
      .when(Boolean(this.error), el => el.child(hint(this.error, t.ansi1, size)))
      .child(div().relative().flex_1().min_h(0).w_full().border_y(1).border_color(t.border)
        .child(rows.length ? v_virtual_list("recent-session-rows", rows.length, size(43), i => sessionKey(rows[i]),
          range => rows.slice(range.start, range.end).map(s => this.row(s, t, size))).size_full()
          .on_item_click((key, cx) => this.select(key, cx)) :
          hint(this.loading ? "Reading session history…" : this.search.value() ? "No matching sessions" : "No sessions found", t.muted, size))
        .when(rows.length > 0, el => el.child(Scrollbar.vertical("recent-session-rows").viewport_from_layout().absolute().inset_0())))
      .when(Boolean(selected && !this.editing), el => el.child(h_flex().h(size(41)).px(12).gap(8).items_center().flex_none()
        .child(label(oneLine(selected.title), t.muted).flex_1().min_w(0))
        .child(button("rename-session", "Rename", t, size, (_e, cx) => this.beginRename(cx)))
        .child(button("resume-session", "Attach", t, size, (_e, cx) => this.resume(cx)))))
      .when(Boolean(this.editing), el => el.child(v_flex().flex_none()
        .child(h_flex().px(12).py(7).gap(8).items_center()
          .child(label("Rename", t.muted)).child(input(this.title, size))
          .child(button("cancel-rename", "Cancel", t, size, (_e, cx) => this.cancelRename(cx)))
          .child(button("save-rename", this.saving ? "Saving…" : "Save", t, size, (_e, cx) => this.save(cx))))
        .when(Boolean(this.editError), el => el.child(hint(this.editError, t.ansi1, size)))));
  }
}
