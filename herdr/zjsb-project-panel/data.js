const SESSION_ID = /^[a-f\d]{8}(?:-[a-f\d]{4}){3}-[a-f\d]{12}$/i;

export const PROJECT_SIDEBAR = "zjsb-project";
export const PROJECT_TEXT_SIZE = "zjsb_text_size";

const small = px => px * 0.9;
const normal = px => px;
const large = px => px * 1.25;

// Use the same scale for text, virtual row heights, and hit-test geometry.
export function projectSize(options) {
  const value = options?.[PROJECT_TEXT_SIZE];
  return value === "small" ? small : value === "large" ? large : normal;
}

export function layoutNode(node, id) {
  if (node?.id === id) return node;
  for (const child of node?.children ?? []) {
    const match = layoutNode(child, id);
    if (match) return match;
  }
  return null;
}

export function projectSidebarVisible(layout) {
  const panel = layoutNode(layout, "panel");
  const body = layoutNode(panel, "panel-body");
  return Boolean(panel && !panel.hidden && body && !body.hidden && body.active === PROJECT_SIDEBAR);
}

// Window sidebar: never pick a terminal from an inactive tab or another
// space. The focused terminal (including a shown replacement) wins.
export function projectSidebarLocation(active, panes, spaces, previous) {
  const space = spaces.find(s => s.id === active?.space) ?? spaces.find(s => s.active);
  if (!space) return null;
  const focused = active?.space === space.id ? active : null;
  const tab = focused?.tab ?? space.tabs.find(t => t.active)?.id;
  const candidates = panes.filter(p => p.tab === tab && p.terminal);
  const terminal = focused?.terminal ? candidates.find(p => p.terminal === focused.terminal)
    : candidates.find(p => p.focused) ?? candidates[0];
  const address = focused?.terminal || terminal?.terminal;
  // Opening a mod-only tab (such as Git Log) should not redirect an already
  // open sidebar to the space's root repo. Never carry it to another space.
  if (!address && previous?.space === space.id) return previous;
  const on = address ? (address.includes("/") ? address.split("/", 1)[0] : null) : space.machine;
  const cwd = (focused?.terminal && focused.cwd) || terminal?.cwd || space.folder;
  return cwd ? { key: JSON.stringify([space.id, on, cwd]), space: space.id, cwd, on } : null;
}

// An explicit branch selection replaces any typed branch/ref filter. Preserve
// quoted ampersands and leave an ordinary commit-message search as typed.
export function withoutBranch(query) {
  const terms = [""];
  let quote = "";
  for (const char of query) {
    if (!quote && char === "&") terms.push("");
    else {
      terms[terms.length - 1] += char;
      if (char === quote) quote = "";
      else if (!quote && (char === "'" || char === '"')) quote = char;
    }
  }
  const rest = terms.filter(term => !/^\s*(branch|ref)\s*:/i.test(term));
  return rest.length === terms.length ? query : rest.map(x => x.trim()).filter(Boolean).join(" & ");
}

// Full-file Git patches often have just one @@ header. Navigate actual runs
// of added/removed rows, not those headers or file metadata notices.
export function changeStarts(rows) {
  const starts = [];
  let inChange = false;
  for (const [index, row] of rows.entries()) {
    const changed = Array.isArray(row) && (row[0][2] === "removed" || row[1][2] === "added");
    if (changed && !inChange) starts.push(index);
    inChange = changed;
  }
  return starts;
}

// GPUI can leave an already visible target in place, and several jumps may
// land at the same offset near EOF. Keep the selected change as the anchor
// while it's visible; after manual scrolling away, navigate from the top.
export function adjacentChange(starts, selected, top, visible, direction) {
  const row = starts[selected];
  if (row >= top - 0.1 && row < top + visible) {
    const next = selected + direction;
    return next >= 0 && next < starts.length ? next : -1;
  }
  return direction > 0 ? starts.findIndex(row => row >= top)
    : starts.findLastIndex(row => row < top);
}

export function diffChangeDestination(starts, selected, top, visible, file, count, direction) {
  const change = adjacentChange(starts, selected, top, visible, direction);
  if (change >= 0) return { file, change };
  const neighbor = file + direction;
  if (neighbor < 0 || neighbor >= count) return null;
  return { file: neighbor, fromEnd: direction < 0 };
}

// Git's NUL format preserves spaces, newlines and non-ASCII characters in paths.
export function parseGit(output) {
  const git = { branch: null, oid: null, upstream: null, ahead: 0, behind: 0, count: 0, files: [] };
  for (const entry of output.split("\0")) {
    if (entry.startsWith("# branch.head ")) git.branch = entry.slice(14);
    else if (entry.startsWith("# branch.oid ")) git.oid = entry.slice(13);
    else if (entry.startsWith("# branch.upstream ")) git.upstream = entry.slice(18);
    else if (entry.startsWith("# branch.ab ")) {
      const match = /^\+([0-9]+) -([0-9]+)$/.exec(entry.slice(12));
      if (match) [git.ahead, git.behind] = [+match[1], +match[2]];
    } else {
      const tracked = /^1 (\S+) (?:\S+ ){6}([\s\S]*)$/.exec(entry);
      const conflict = /^u (\S+) (?:\S+ ){8}([\s\S]*)$/.exec(entry);
      const file = conflict ? { code: conflict[1], path: conflict[2] }
        : entry.startsWith("? ") ? { code: "??", path: entry.slice(2) }
        : tracked ? { code: tracked[1], path: tracked[2] } : null;
      if (file) {
        git.count++;
        if (git.files.length < 300) git.files.push(file);
      }
    }
  }
  return git;
}

export function withWorktreeStats(files, stats) {
  if (!stats || typeof stats !== "object" || Array.isArray(stats)) return files;
  return files.map(file => {
    if (!Object.hasOwn(stats, file.path)) return file;
    const lines = stats[file.path];
    if (lines === null) return { ...file, binary: true };
    return Array.isArray(lines) && lines.length === 2 && lines.every(n => Number.isSafeInteger(n) && n >= 0)
      ? { ...file, stats: lines } : file;
  });
}

export function parseSessions(output) {
  return output.split("\n").filter(Boolean).map(line => JSON.parse(line)).filter(session =>
    (session.kind === "codex" || session.kind === "claude") && typeof session.id === "string" &&
    SESSION_ID.test(session.id) && typeof session.cwd === "string" && session.cwd &&
    typeof session.title === "string" && Number.isFinite(session.updated_ms));
}

export const sessionKey = session => session.kind + ":" + session.id;

export function sessionDisplayPath(cwd) {
  if (!cwd.startsWith("\\\\?\\")) return cwd;
  const path = cwd.slice(4);
  if (/^[a-z]:\\/i.test(path)) return path;
  if (/^UNC\\[^\\]+\\[^\\]+/i.test(path)) return "\\\\" + path.slice(4);
  return cwd;
}

export function filterSessions(rows, query) {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return rows.filter(row => {
    const text = [row.kind, row.title, row.cwd, row.id].join(" ").toLowerCase();
    return words.every(word => text.includes(word));
  });
}

export function resumeArgs(session, programs = {}) {
  const custom = programs[session.kind];
  const executable = typeof custom === "string" && custom ? custom : session.kind;
  return [executable, session.kind === "codex" ? "resume" : "--resume", session.id];
}

// Herdr retains argv for programs it launched directly. Match the actual resume
// arguments, never the window title or text typed into an arbitrary terminal.
export function runningTarget(expected, machine, terminals, panes) {
  const basename = path => path.split(/[/\\]/).pop().replace(/\.(exe|cmd)$/i, "");
  for (const terminal of terminals) {
    const { address, argv, state } = terminal;
    if (typeof address !== "string" || !Array.isArray(argv) || argv.length < 3) continue;
    const on = address.includes("/") ? address.split("/")[0] : null;
    if (on !== machine || state !== "live" || terminal.exit_code != null) continue;
    // Herdr runs explicit commands through a login shell, then leaves a shell
    // open when the program exits. The recorded foreground kind guards against
    // focusing a pane that already went back to its prompt.
    const args = argv[1] === "-lic" && argv[2] === '"$@"; exec "$0" -li' ? argv.slice(4) : argv;
    const executable = typeof args[0] === "string" && (expected[0] === args[0] ||
      (!/[/\\]/.test(expected[0]) && basename(expected[0]) === basename(args[0])));
    if (!executable || args[1] !== expected[1] || args[2] !== expected[2]) continue;
    const pane = panes.find(pane => pane.terminal === address);
    if (pane && !pane.program?.shell) return pane.pane;
  }
  return null;
}
