// All offsets are UTF-16, like the helper's syntax spans and JS slice().
export function diffMatches(rows, needle, { limit = 10000, side: scope = null } = {}) {
  const hits = [], byLine = new Map();
  if (!needle) return { hits, byLine, limited: false };
  const re = new RegExp(needle.replace(/[.*+?^$(){}|[\]\\]/g, "\\$&"), "giu");
  for (const [row, pair] of rows.entries()) {
    if (!Array.isArray(pair)) continue;
    for (const [side, [number, text]] of pair.entries()) {
      if (number == null || (scope !== null && scope !== side)) continue;
      for (const match of text.matchAll(re)) {
        if (hits.length >= limit) return { hits, byLine, limited: true };
        const hit = { row, side, start: match.index, end: match.index + match[0].length, index: hits.length };
        hits.push(hit);
        const key = row * 2 + side;
        if (!byLine.has(key)) byLine.set(key, []);
        byLine.get(key).push(hit);
      }
    }
  }
  return { hits, byLine, limited: false };
}

// GPUI rounds fixed virtual items to window pixels. Pass it an exact pixel
// pitch and use that same value when converting a scrolled pointer to a row.
export function diffRowPitch(height, zoom) {
  return Math.max(1, Math.round(height * zoom)) / zoom;
}

export function diffRowAt(y, offset, viewport, pitch, count, clamp) {
  if (!count || viewport <= 0 || (!clamp && (y < 0 || y >= viewport))) return -1;
  const local = clamp ? Math.max(0, Math.min(y, viewport - 0.0001)) : y;
  const row = Math.floor((offset + local) / pitch);
  return clamp ? Math.max(0, Math.min(count - 1, row)) : row < count ? row : -1;
}

const ascii = /^[\x00-\x7f]*$/;
const mark = /\p{Mark}/u;
const emoji = /\p{Emoji_Presentation}/u;
const regional = n => n >= 0x1f1e6 && n <= 0x1f1ff;
const fullwidth = n => n >= 0x1100 && (n <= 0x115f || n === 0x2329 || n === 0x232a ||
  (n >= 0x2e80 && n <= 0xa4cf && n !== 0x303f) || (n >= 0xac00 && n <= 0xd7a3) ||
  (n >= 0xf900 && n <= 0xfaff) || (n >= 0xfe10 && n <= 0xfe19) ||
  (n >= 0xfe30 && n <= 0xfe6f) || (n >= 0xff00 && n <= 0xff60) ||
  (n >= 0xffe0 && n <= 0xffe6) || (n >= 0x20000 && n <= 0x3fffd));

// Match terminal-style cells for non-ASCII, without splitting surrogate
// pairs, combining sequences, or joined emoji during pointer selection.
function* cells(text) {
  let end = 0, width = 0, joined = false, flag = false;
  for (const char of text) {
    const n = char.codePointAt(0);
    if (n === 0x200d) { end += char.length; joined = true; continue; }
    if (mark.test(char) || (n >= 0x1f3fb && n <= 0x1f3ff)) {
      end += char.length;
      if (n === 0xfe0f || n === 0x20e3) width = Math.max(width, 2);
      continue;
    }
    const w = fullwidth(n) || emoji.test(char) ? 2 : 1;
    if (joined || (flag && regional(n))) {
      end += char.length;
      width = Math.max(width, w);
      joined = flag = false;
    } else {
      if (end) yield [end, width];
      end += char.length;
      width = w;
      flag = regional(n);
    }
  }
  if (end) yield [end, width];
}

export function utf16AtColumn(text, column, glyph = false) {
  if (ascii.test(text)) return Math.max(0, Math.min(text.length, glyph ? Math.floor(column) : Math.round(column)));
  let before = 0, x = 0;
  for (const [end, width] of cells(text)) {
    if (column < x + (glyph ? width : width / 2)) return before;
    x += width;
    before = end;
  }
  return text.length;
}

export function columnAtUtf16(text, offset) {
  const prefix = text.slice(0, offset);
  if (ascii.test(prefix)) return prefix.length;
  let x = 0;
  for (const [, width] of cells(prefix)) x += width;
  return x;
}

// Font shaping depends on the run boundaries. Keep these based on syntax only,
// never on the transient pointer selection or the current search matches.
export function diffSyntaxRuns(text, spans = []) {
  const runs = [];
  let cursor = 0;
  for (const [start, end, kind] of spans) {
    if (start > cursor) runs.push([text.slice(cursor, start), null]);
    runs.push([text.slice(start, end), kind]);
    cursor = end;
  }
  if (cursor < text.length || !runs.length) runs.push([text.slice(cursor) || " ", null]);
  return runs;
}

// Background coordinates use the same display cells as pointer hit testing.
// Resolve all non-ASCII endpoints in one pass, including long lines with many hits.
export function diffBackgrounds(text, hits = [], selection) {
  const ranges = hits.map(({ start, end, index }) => [start, end, index]);
  if (selection && selection[1] > selection[0]) {
    const [from, to] = selection;
    ranges.push([from, to, null]); // null is selection; paint it above search matches.
  }
  if (!ranges.length || ascii.test(text)) return ranges;
  const offsets = [...new Set(ranges.flatMap(([start, end]) => [start, end]))].sort((a, b) => a - b);
  const positions = new Map();
  let cursor = 0, previous = 0, x = 0;
  for (const [end, width] of cells(text)) {
    while (offsets[cursor] < end) {
      const offset = offsets[cursor++];
      positions.set(offset, [x, offset === previous ? x : x + width]);
    }
    if (cursor === offsets.length) break;
    previous = end;
    x += width;
  }
  for (; cursor < offsets.length; cursor++) positions.set(offsets[cursor], [x, x]);
  return ranges.map(([start, end, index]) => [positions.get(start)[0], positions.get(end)[1], index]);
}

const comparePoints = (a, b) => a.row - b.row || a.offset - b.offset;

export function selectionUnit(text, point, mode) {
  const { row, offset } = point;
  const at = offset => ({ row, offset });
  if (mode === "line") return { start: at(0), end: at(text.length) };
  if (mode === "word" && offset < text.length) {
    // Treat code identifiers (including _ and $) and runs of whitespace
    // as units. A punctuation mark or emoji is one visual character.
    for (const match of text.matchAll(/[\p{ID_Continue}$]+|\s+/gu)) {
      const start = match.index, end = start + match[0].length;
      if (start <= offset && offset < end) return { start: at(start), end: at(end) };
      if (start > offset) break;
    }
    let start = 0;
    for (const [end] of cells(text)) {
      if (start <= offset && offset < end) return { start: at(start), end: at(end) };
      start = end;
    }
  }
  return { start: point, end: point };
}

export function dragDiffSelection(side, origin, target) {
  if (comparePoints(target.start, origin.start) < 0) return { side, anchor: origin.end, end: target.start };
  return { side, anchor: origin.start, end: comparePoints(target.end, origin.end) >= 0 ? target.end : origin.end };
}

// Use the diff surface (not the OS appearance) to follow the active theme,
// including a per-layout light/dark override or a custom palette.
export function diffRowTint(surface) {
  const rgb = /^#([\da-f]{2})([\da-f]{2})([\da-f]{2})/i.exec(surface);
  const dark = rgb && rgb.slice(1).reduce((sum, value, i) =>
    sum + parseInt(value, 16) * [0.2126, 0.7152, 0.0722][i], 0) < 128;
  return dark ? "55" : "22";
}

function endpoints(selection) {
  const { anchor: a, end: b } = selection;
  return comparePoints(a, b) <= 0 ? [a, b] : [b, a];
}

export function selectedRange(selection, side, row, length) {
  if (!selection || selection.side !== side) return null;
  const [a, b] = endpoints(selection);
  if (row < a.row || row > b.row) return null;
  return [row === a.row ? a.offset : 0, row === b.row ? b.offset : length];
}

export function selectedDiffText(rows, selection) {
  if (!selection) return "";
  const [a, b] = endpoints(selection), { side } = selection;
  const lines = [];
  for (let row = a.row; row <= b.row; row++) {
    const cell = rows[row]?.[side];
    if (!Array.isArray(cell) || cell[0] == null) continue;
    const text = cell[1];
    lines.push(text.slice(...selectedRange(selection, side, row, text.length)));
  }
  return lines.join("\n");
}
