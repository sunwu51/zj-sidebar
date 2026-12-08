import { div } from "gpui-kit";
import { Button, Scrollbar, v_virtual_list } from "gpui-base";
import { appHome, exec, window } from "herdr";

export const MOD = "zjsb-project-panel";
export const oneLine = text => text.replace(/[\r\n\t]/g, " ").trim();
export const shortError = error => oneLine(String(error)).slice(0, 220);
export const label = (text, color) => div().truncate().text_color(color).child(text);
export function pathLabel(path, color) {
  const text = oneLine(path);
  return div().whitespace_nowrap().overflow_hidden().text_ellipsis_start().text_color(color).tooltip(text).child(text);
}
export const button = (id, text, t, size, click) => div().id(id).cursor_pointer().px(8).py(3).rounded(5)
  .text_size(size(11)).text_color(t.muted).border_1().border_color(t.border)
  .hover(el => el.bg(t.hover).text_color(t.foreground)).when(Boolean(click), el => el.on_click(click)).child(text);

export function helperPath(on, override) {
  const ext = window()?.platform === "windows" ? ".exe" : "";
  return override ?? (on ? "zjsb-helper" : `${appHome()}/mods/${MOD}/bin/zjsb-helper${ext}`);
}

export function query(spec, command, ...args) {
  return helperQuery(spec, command, args);
}

export async function helperQuery(spec, command, args, timeout = 12000) {
  const { cwd, on, helper } = spec;
  const result = await exec(helperPath(on, helper), [command, cwd, ...args], { cwd, on, timeout });
  if (result.code !== 0) throw new Error(result.stderr || `Git helper exited with ${result.code}`);
  return JSON.parse(result.stdout);
}

export function list(id, rows, height, key, row, onSelect, onMenu) {
  const items = v_virtual_list(id, rows.length, height, i => key(rows[i], i),
    range => rows.slice(range.start, range.end).map(row)).size_full();
  if (onSelect) items.on_item_click(onSelect);
  if (onMenu) items.on_item_secondary_click((key, event, cx) => {
    cx.stop_propagation();
    onMenu(key, event.position);
  });
  return div().relative().flex_1().min_h(0).w_full().child(items)
    .child(Scrollbar.vertical(id).viewport_from_layout().absolute().inset_0());
}

export const navButton = (id, title, t, size, enabled, click) => Button.new(id).h(size(26)).px(8).flex_none()
  .rounded(5).border_1().border_color(t.border).text_size(size(11)).text_color(enabled ? t.foreground : t.dim)
  .disabled(!enabled).accessibility_label(title).child(title)
  .when(enabled, el => el.cursor_pointer().hover(btn => btn.bg(t.hover)).on_click(click));

export const GIT_CHANGED = MOD + ".gitChanged";
export const SESSIONS_CHANGED = MOD + ".sessionsChanged";
