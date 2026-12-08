import assert from "node:assert/strict";
import test from "node:test";
import { adjacentChange, changeStarts, diffChangeDestination, filterSessions, layoutNode, parseGit, parseSessions, PROJECT_SIDEBAR,
  PROJECT_TEXT_SIZE, projectSidebarLocation, projectSidebarVisible, projectSize, resumeArgs, runningTarget, sessionDisplayPath, withoutBranch, withWorktreeStats }
  from "./zjsb-project-panel/data.js";
import { addFloatingShellKey, withProjectSidebar, withProjectTabs } from "./sidebar-layout.mjs";
import { columnAtUtf16, diffBackgrounds, diffMatches, diffRowAt, diffRowPitch, diffRowTint, diffSyntaxRuns, dragDiffSelection, selectedDiffText,
  selectionUnit, utf16AtColumn } from "./zjsb-project-panel/diff-data.js";

test("diff search scans both versions using case-insensitive literal UTF-16 offsets", () => {
  const rows = ["@@", [[1, "🙂 a[x] A[x]", "removed"], [1, "A[x]", "added"]]];
  const { hits, byLine, limited } = diffMatches(rows, "a[x]");
  assert.deepEqual(hits.map(({ row, side, start, end }) => [row, side, start, end]),
    [[1, 0, 3, 7], [1, 0, 8, 12], [1, 1, 0, 4]]);
  assert.equal(byLine.get(2).length, 2);
  assert.equal(limited, false);
  assert.equal(diffMatches(rows, "a[x]", { limit: 2 }).limited, true);
  assert.deepEqual(diffMatches(rows, "a[x]", { side: 0 }).hits.map(hit => hit.side), [0, 0]);
  assert.deepEqual(diffMatches(rows, "a[x]", { side: 1 }).hits.map(hit => hit.side), [1]);
  assert.equal(diffMatches(rows, "a[x]", { side: 1, limit: 1 }).limited, false);
});

test("one-sided diff selection preserves text and skips alignment placeholders", () => {
  const text = "中🙂e\u0301hello";
  assert.equal(utf16AtColumn(text, 2), 1);
  assert.equal(utf16AtColumn(text, 4), 3);
  assert.equal(utf16AtColumn(text, 5), 5);
  assert.equal(columnAtUtf16(text, 5), 5);
  const rows = [
    [[1, text, ""], [1, text, ""]],
    [[null, "", ""], [2, "only the other side", "added"]],
    [[2, "world", ""], [3, "world", ""]],
  ];
  assert.equal(selectedDiffText(rows, { side: 0, anchor: { row: 2, offset: 3 }, end: { row: 0, offset: 1 } }),
    "🙂e\u0301hello\nwor");
});

test("double-click picks the hit glyph and selects one identifier, punctuation or emoji", () => {
  const text = "let $résumé_id = 👩‍💻";
  const word = "$résumé_id";
  const at = offset => ({ row: 1, offset });
  const unit = column => selectionUnit(text, at(utf16AtColumn(text, column, true)), "word");
  assert.deepEqual(unit(4 + word.length - 0.1), { start: at(4), end: at(4 + word.length) });
  assert.deepEqual(unit(15.8), { start: at(15), end: at(16) });
  assert.deepEqual(unit(18.7), { start: at(17), end: at(text.length) });
  assert.deepEqual(selectionUnit(text, at(4), "line"), { start: at(0), end: at(text.length) });
});

test("word dragging extends whole words in either direction and preserves the original word", () => {
  const before = [[1, "one alpha", ""], [2, "beta two", ""]];
  const rows = before.map(row => [row, [null, "", ""]]);
  const unit = (row, offset) => selectionUnit(before[row][1], { row, offset }, "word");
  assert.equal(selectedDiffText(rows, dragDiffSelection(0, unit(0, 5), unit(0, 6))), "alpha");
  assert.equal(selectedDiffText(rows, dragDiffSelection(0, unit(0, 5), unit(1, 1))), "alpha\nbeta");
  assert.equal(selectedDiffText(rows, dragDiffSelection(0, unit(1, 1), unit(0, 5))), "alpha\nbeta");
});

test("dark surfaces get stronger diff highlights than light surfaces", () => {
  assert.equal(diffRowTint("#18191B"), "55");
  assert.equal(diffRowTint("#FFFFFF"), "22");
});

test("large text and zoom use the painted row pitch for a deeply scrolled selection", () => {
  // At 100% the old equation used 26.25px but GPUI advances by 26px.
  const pitch = diffRowPitch(26.25, 1);
  assert.equal(pitch, 26);
  assert.equal(diffRowAt(293.48, 3621, 594, pitch, 1501, false), 150);
  assert.equal(diffRowAt(6.25, 28600, 500, pitch, 1501, false), 1100);
  const zoom = 1.2, zoomed = diffRowPitch(26.25, zoom);
  assert.equal(zoomed * zoom, 32);
  const offset = 1093 * zoomed + 9;
  assert.equal(diffRowAt(7 * zoomed + 5 / zoom - 9, offset, 440, zoomed, 1501, false), 1100);
  assert.equal(diffRowAt(-10, offset, 440, zoomed, 1501, false), -1);
  assert.equal(diffRowAt(-10, offset, 440, zoomed, 1501, true), 1093);
});

test("diff selection and search produce backgrounds rather than changing the syntax runs", () => {
  const text = "const cost = 42;";
  assert.deepEqual(diffSyntaxRuns(text, [[0, 5, "k"], [13, 15, "n"]]),
    [["const", "k"], [" cost = ", null], ["42", "n"], [";", null]]);
  assert.deepEqual(diffBackgrounds(text, [], [7, 7]), []); // a click alone paints nothing
  assert.deepEqual(diffBackgrounds(text, [{ start: 13, end: 15, index: 0 }], [7, 14]),
    [[13, 15, 0], [7, 14, null]]);
  const unicode = "🙂a\u0301界z";
  assert.deepEqual(diffBackgrounds(unicode, [{ start: 3, end: 4, index: 0 }, { start: 5, end: 6, index: 1 }], [2, 5]),
    [[2, 3, 0], [5, 6, 1], [2, 5, null]]);
});

test("recent-session search combines agent, path and title without changing recent order", () => {
  const rows = [
    { kind: "codex", title: "Fix tests", cwd: "/one/tools", id: "a" },
    { kind: "claude", title: "Fix tests", cwd: "/two/tools", id: "b" },
    { kind: "codex", title: "Early notes", cwd: "/one/tools", id: "c" },
  ];
  assert.deepEqual(filterSessions(rows, " CODEX /one ").map(s => s.id), ["a", "c"]);
  assert.deepEqual(filterSessions(rows, "claude FIX /two").map(s => s.id), ["b"]);
});

test("right sidebar shares the bundled stack without changing the terminal or stock panels", () => {
  const tabs = { id: "tabs", content: { mod: "sheet-tabs" } };
  const main = { id: "main", content: { tab: "active", pane: { gap: 8 } } };
  const files = { id: "files", content: { mod: "files", props: { bare: true } } };
  const changes = { id: "changes", content: { mod: "changes", props: { bare: true } } };
  const body = { id: "panel-body", type: "stack", active: "changes", children: [files, changes] };
  const panel = { id: "panel", hidden: true, size: { px: 368 }, children: [body] };
  const stock = { children: [tabs, { id: "sheet", children: [main, panel] }], options: { pane_gaps: { default: "off" } } };
  const installed = withProjectSidebar(stock);
  assert.equal(tabs.content.mod, "sheet-tabs");
  assert.equal(body.children.length, 2);
  assert.deepEqual(layoutNode(installed, "main"), main);
  assert.deepEqual(layoutNode(installed, "panel-body").children.slice(0, 2), [files, changes]);
  assert.deepEqual(layoutNode(installed, PROJECT_SIDEBAR).content,
    { mod: "zjsb-project-panel", props: { sidebar: true } });
  assert.deepEqual(installed.options.pane_gaps, stock.options.pane_gaps);
  assert.equal(stock.options[PROJECT_TEXT_SIZE], undefined);
  const textOption = installed.options[PROJECT_TEXT_SIZE];
  assert.equal(textOption.default, "default");
  assert.deepEqual(textOption.choices.map(({ value }) => value), ["small", "default", "large"]);
  assert.equal(projectSidebarVisible(installed), false);
  layoutNode(installed, "panel").hidden = false;
  assert.equal(projectSidebarVisible(installed), false);
  layoutNode(installed, "panel-body").active = PROJECT_SIDEBAR;
  assert.equal(projectSidebarVisible(installed), true);
  assert.deepEqual(withProjectSidebar(installed), installed);
  assert.throws(() => withProjectSidebar({ children: [main] }), /expected tab bar/);
  assert.throws(() => withProjectTabs("unsupported newer version"), /Unsupported Herdr sheet-tabs/);
});

test("the floating shell shortcut is layout-scoped and preserves custom bindings", () => {
  const layout = "layout:zjsb-main";
  const command = "zjsb-sheet-tabs.toggle-floating-shell";
  const keys = { global: { f2: "tab.rename" }, [layout]: { "ctrl-shift-b": "layout.toggle:panel" } };
  const installed = addFloatingShellKey(keys, "win32");
  assert.deepEqual(installed[layout], { ...keys[layout], "ctrl-shift-u": command });
  assert.equal(installed.global, keys.global);
  assert.equal(addFloatingShellKey(installed, "win32"), installed);
  assert.equal(addFloatingShellKey(keys, "darwin")[layout]["cmd-shift-u"], command);
  const conflict = { terminal: { "ctrl-shift-u": "terminal" } };
  assert.equal(addFloatingShellKey(conflict, "win32"), conflict);
  const custom = { [layout]: { f8: command } };
  assert.equal(addFloatingShellKey(custom, "win32"), custom);
});

test("the text size applies the same scale to glyphs and virtual rows", () => {
  const large = projectSize({ [PROJECT_TEXT_SIZE]: "large" });
  const small = projectSize({ [PROJECT_TEXT_SIZE]: "small" });
  assert.equal(large(12), 15);
  assert.equal(large(21), 26.25);
  assert.equal(small(30), 27);
  assert.equal(projectSize({ [PROJECT_TEXT_SIZE]: "unknown" })(12), 12);
  assert.equal(projectSize()(11), 11);
});

test("sidebar follows the focused terminal per tab and preserves its machine", () => {
  const spaces = [{
    id: "s", active: true, folder: "/project", machine: null,
    tabs: [{ id: "one", active: true }, { id: "two" }, { id: "log" }],
  }];
  const panes = [
    { pane: "p1", tab: "one", terminal: "t1", cwd: "/one" },
    { pane: "p2", tab: "one", terminal: "t2", cwd: "/two" },
    { pane: "p3", tab: "two", terminal: "vps/t3", cwd: "/three" },
  ];
  const location = (tab, terminal, cwd) => projectSidebarLocation({ space: "s", tab, terminal, cwd }, panes, spaces);
  assert.equal(location("one", "t2").cwd, "/two");
  assert.equal(location("one", "t2", "/two/sub").cwd, "/two/sub");
  assert.equal(location("two", "vps/t3").on, "vps");
  assert.equal(location("two", "vps/t3").cwd, "/three");
  assert.equal(location("log", null).cwd, "/project");
  const last = location("two", "vps/t3");
  assert.equal(projectSidebarLocation({ space: "s", tab: "log" }, panes, spaces, last), last);
  assert.equal(projectSidebarLocation({ space: "s", tab: "log" }, panes, spaces, { ...last, space: "else" }).cwd, "/project");
  assert.equal(projectSidebarLocation(null, panes, spaces).cwd, "/one");
  assert.equal(projectSidebarLocation(null, panes, []), null);
});

test("branch dropdown replaces the typed scope without losing quoted filters", () => {
  assert.equal(withoutBranch("branch:main & msg:'fix A&B' & author:Lin"), "msg:'fix A&B' & author:Lin");
  assert.equal(withoutBranch("Improve A&B"), "Improve A&B");
  assert.equal(withoutBranch("REF:origin/main"), "");
});

test("change navigation finds separate runs even in a single full-file Git hunk", () => {
  const context = [[1, "same", ""], [1, "same", ""]];
  const replace = [[2, "before", "removed"], [2, "after", "added"]];
  const insert = [[null, "", ""], [3, "added", "added"]];
  const remove = [[4, "removed", "removed"], [null, "", ""]];
  assert.deepEqual(changeStarts(["@@ -1,5 +1,5 @@", context, replace, insert, context, remove]), [2, 5]);
  assert.deepEqual(changeStarts(["binary file differs", "File mode or metadata changed", context]), []);
});

test("change navigation follows manual scroll and keeps stepping when landings clamp at EOF", () => {
  const starts = [4, 31, 57, 59];
  assert.equal(adjacentChange(starts, -1, 0, 24, 1), 0);
  assert.equal(adjacentChange(starts, 0, 0, 24, 1), 1);
  assert.equal(adjacentChange(starts, 0, 0, 24, -1), -1);
  assert.equal(adjacentChange(starts, 0, 18.5, 24, 1), 1);
  assert.equal(adjacentChange(starts, 0, 35, 24, -1), 1);
  assert.equal(adjacentChange(starts, 2, 36, 24, 1), 3);
  assert.equal(adjacentChange(starts, 3, 36, 24, 1), -1);
  assert.equal(adjacentChange(starts, 3, 36, 24, -1), 2);
});

test("hunk navigation crosses file boundaries in both directions", () => {
  const starts = [5, 24];
  assert.deepEqual(diffChangeDestination(starts, 0, 0, 16, 1, 3, 1), { file: 1, change: 1 });
  assert.deepEqual(diffChangeDestination(starts, 1, 16, 16, 1, 3, 1), { file: 2, fromEnd: false });
  assert.deepEqual(diffChangeDestination(starts, 0, 0, 16, 1, 3, -1), { file: 0, fromEnd: true });
  assert.deepEqual(diffChangeDestination([], -1, 0, 16, 1, 3, -1), { file: 0, fromEnd: true });
  assert.equal(diffChangeDestination(starts, 0, 0, 16, 0, 3, -1), null);
  assert.equal(diffChangeDestination(starts, 1, 16, 16, 2, 3, 1), null);
});

test("Git status keeps unusual paths intact and decodes the tracking branch", () => {
  const records = [
    "# branch.oid 0b4f598d",
    "# branch.head main",
    "# branch.upstream origin/main",
    "# branch.ab +12 -3",
    "1 .M N... 100644 100644 100644 0b4f598d 0b4f598d  space\t&\n中文.md",
    "u UU N... 100644 100644 100644 100644 0b4f598d 0b4f598d 0b4f598d conflicted",
    "? new file",
  ];
  const result = parseGit(records.join("\0") + "\0");
  assert.equal(result.branch, "main");
  assert.equal(result.upstream, "origin/main");
  assert.deepEqual([result.ahead, result.behind, result.count], [12, 3, 3]);
  assert.deepEqual(result.files, [
    { code: ".M", path: " space\t&\n中文.md" },
    { code: "UU", path: "conflicted" },
    { code: "??", path: "new file" },
  ]);
});

test("worktree badges distinguish text counts, binary, and unavailable counts", () => {
  const files = [
    { path: "space\t&\n中文.md", code: ".M" },
    { path: "image", code: "??" },
    { path: "constructor", code: ".M" },
    { path: "metadata", code: ".M" },
  ];
  assert.deepEqual(withWorktreeStats(files, { [files[0].path]: [3, 2], image: null, metadata: [0, 0] }), [
    { ...files[0], stats: [3, 2] }, { ...files[1], binary: true }, files[2], { ...files[3], stats: [0, 0] },
  ]);
});

const id = "11111111-1111-1111-1111-111111111111";
const session = { kind: "codex", id, title: "Planning", cwd: "/tmp/project", updated_ms: 1 };

test("session display shortens Windows extended paths without changing recorded directories", () => {
  const windows = "c:\\Work\\项目";
  const unc = "\\\\server\\share\\project";
  const device = "\\\\?\\Volume{example}\\project";
  const cases = [
    ["\\\\?\\" + windows, windows],
    ["\\\\?\\unc\\server\\share\\project", unc],
    [windows, windows],
    [unc, unc],
    [device, device],
    [session.cwd, session.cwd],
  ];
  for (const [cwd, expected] of cases) {
    const [record] = parseSessions(JSON.stringify({ ...session, cwd }));
    assert.equal(sessionDisplayPath(record.cwd), expected);
    assert.equal(record.cwd, cwd);
  }
});

test("history validates records before generating resume arguments", () => {
  const invalid = { ...session, id: "--help" };
  const claude = { ...session, kind: "claude" };
  const records = parseSessions([session, invalid, claude].map(x => JSON.stringify(x)).join("\n"));
  assert.deepEqual(records.map(x => resumeArgs(x)), [["codex", "resume", id], ["claude", "--resume", id]]);
});

test("only focuses the live matching resume invocation on the same machine", () => {
  const argv = resumeArgs(session);
  const wrapped = ["/bin/zsh", "-lic", '"$@"; exec "$0" -li', "/bin/zsh", ...argv];
  const active = { address: "t3", state: "live", argv: wrapped };
  const pane = { pane: "p3", terminal: "t3", program: { shell: false } };
  assert.equal(runningTarget(argv, null, [active], [pane]), "p3");
  assert.equal(runningTarget(argv, "remote", [active], [pane]), null);
  assert.equal(runningTarget(argv, null, [{ ...active, state: "finished" }], [pane]), null);
  assert.equal(runningTarget(argv, null, [active], [{ ...pane, program: { shell: true } }]), null);
  assert.equal(runningTarget(
    argv, null, [{ ...active, argv: [...wrapped.slice(0, -1), "22222222-2222-2222-2222-222222222222"] }], [pane]
  ), null);
});
