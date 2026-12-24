import { basicSetup } from "codemirror";
import { EditorView } from "@codemirror/view";
import { EditorState } from "@codemirror/state";
import { javascript } from "@codemirror/lang-javascript";
import { SearchCursor, search, openSearchPanel, setSearchQuery, SearchQuery, findNext } from "@codemirror/search";
import { MergeView, unifiedMergeView, Change, getChunks } from "@codemirror/merge";

const { invoke } = window.__TAURI__.core;
const app = document.getElementById("app");
const report = (name, data) => invoke("report", { line: JSON.stringify({ name, ...data }) });
const frame = () => new Promise((r) => requestAnimationFrame(r));
const painted = async () => { await frame(); await frame(); };
const round = (n) => Math.round(n * 10) / 10;
// Tauri adds a nonce to style-src, which disables 'unsafe-inline'. CodeMirror needs that nonce or its styles are blocked.
const cspNonce = EditorView.cspNonce.of(document.querySelector("style").nonce);
const readOnly = [cspNonce, basicSetup, EditorState.readOnly.of(true), EditorView.editable.of(false)];

async function load(name) {
  const t = performance.now();
  const text = new TextDecoder().decode(await invoke("sample", { name }));
  return [text, round(performance.now() - t)];
}

async function timed(f) { const t = performance.now(); const r = f(); await painted(); return [r, round(performance.now() - t)]; }

/** Scrolls for `n` frames and returns the average and worst time between frames. */
async function scroll(el, axis = "scrollTop", n = 60) {
  const max = axis === "scrollTop" ? el.scrollHeight - el.clientHeight : el.scrollWidth - el.clientWidth;
  await frame(); let last = performance.now(), worst = 0, start = last;
  for (let i = 1; i <= n; i++) { el[axis] = (max * i) / n; await frame(); const now = performance.now(); worst = Math.max(worst, now - last); last = now; }
  if (axis === "scrollTop" && max <= 0) throw new Error("nothing to scroll: the measurement is invalid");
  return { avg: round((last - start) / n), worst: round(worst), range: Math.round(max) };
}

/** True when three points down the middle of the window show text or a collapsed block, not an empty gap. */
const filled = () => [0.2, 0.5, 0.8].every((y) => {
  const el = document.elementFromPoint(120, innerHeight * y);
  return el?.closest(".cm-line, .cm-collapsedLines, .cm-deletedChunk");
});
/** Time until `ok()` holds, or null after `limit` ms. */
async function until(ok, limit = 4000) { const t = performance.now(); while (!ok()) { if (performance.now() - t > limit) return null; await frame(); } return round(performance.now() - t); }

/** What the frame times hide: blank frames at wheel speed (120 px per frame), and how long a jump to the middle takes to show text and colors. */
async function visible(el, colors) {
  el.scrollTop = 0; await until(filled); let blank = 0;
  const times = []; await frame(); let last = performance.now();
  for (let i = 0; i < 90; i++) { el.scrollTop += 120; await frame(); const now = performance.now(); times.push(now - last); last = now; if (!filled()) blank++; }
  el.scrollTop = el.scrollHeight / 2;
  await frame();
  const text = await until(filled);
  const color = colors ? await until(() => el.querySelector(".cm-line span[class]:not(.cm-changedText)")) : undefined;
  const wheel = { avg: round(times.reduce((x, y) => x + y) / times.length), worst: round(Math.max(...times)), late: times.filter((x) => x > 25).length };
  return { wheel, blankOf90: blank, jumpText: text, jumpColors: color };
}

/** Narrows the view by 10 px per frame, as when dragging the edge of the window. */
async function resize() {
  await painted(); const times = []; let last = performance.now();
  for (let i = 1; i <= 30; i++) { app.style.width = `${1200 - 10 * i}px`; await frame(); const now = performance.now(); times.push(now - last); last = now; }
  app.style.width = ""; await painted();
  return { avg: round(times.reduce((x, y) => x + y) / times.length), worst: round(Math.max(...times)), late: times.filter((x) => x > 25).length };
}

async function openFile(label, text, exts) {
  const [view, open] = await timed(() => new EditorView({ parent: app, state: EditorState.create({ doc: text, extensions: [...readOnly, search(), ...exts] }) }));
  const oneLine = view.state.doc.lines === 1 && !view.lineWrapping;
  const vertical = oneLine ? undefined : await scroll(view.scrollDOM);
  const horizontal = await scroll(view.scrollDOM, "scrollLeft");
  const t = performance.now(); let hits = 0;
  for (const c = new SearchCursor(view.state.doc, "value1"); !c.next().done; ) hits++;
  const find = round(performance.now() - t);
  const [, highlight] = await timed(() => { openSearchPanel(view); view.dispatch({ effects: setSearchQuery.of(new SearchQuery({ search: "value1" })) }); findNext(view); });
  const seen = oneLine ? undefined : await visible(view.scrollDOM, exts.length > 0 && label.endsWith("colors"));
  await report(label, { open, resize: await resize(), seen, vertical, horizontal, find, hits, highlight });
  view.destroy();
}

/** Turns the line hunks from the core into the offsets that @codemirror/merge expects. */
function toChanges(a, b, hunks) {
  const starts = (s) => { const o = [0]; for (let i = s.indexOf("\n"); i >= 0; i = s.indexOf("\n", i + 1)) o.push(i + 1); o.push(s.length); return o; };
  const [x, y] = [starts(a), starts(b)];
  return hunks.map(([a0, a1, b0, b1]) => new Change(x[a0], x[a1], y[b0], y[b1]));
}

async function diffs() {
  const [[a], [b]] = [await load("diff-old"), await load("diff-new")];
  const t = performance.now();
  const changes = toChanges(a, b, await invoke("hunks"));
  const core = round(performance.now() - t);
  const diffConfig = { override: (x, y) => { calls.push([x.length, y.length]); return x === a && y === b ? changes : [new Change(0, x.length, 0, y.length)]; } };
  const calls = [];
  const collapseUnchanged = { margin: 3, minSize: 4 };
  for (const [kind, config] of [["override", diffConfig], ["own-diff", undefined]]) {
    const [u, open] = await timed(() => new EditorView({ parent: app, doc: b, extensions: [...readOnly, javascript(), unifiedMergeView({ original: a, diffConfig: config, collapseUnchanged, mergeControls: false })] }));
    await report(`diff-unified-${kind}`, { core, open, chunks: getChunks(u.state)?.chunks.length, expected: changes.length, overrideCalls: calls.length, seen: await visible(u.scrollDOM, true), scroll: await scroll(u.scrollDOM) });
    u.destroy(); calls.length = 0;
    const ext = [...readOnly, javascript()];
    const [m, open2] = await timed(() => new MergeView({ parent: app, a: { doc: a, extensions: ext }, b: { doc: b, extensions: ext }, diffConfig: config, collapseUnchanged }));
    await report(`diff-side-${kind}`, { open: open2, chunks: m.chunks.length, overrideCalls: calls.length, seen: await visible(m.dom, true), scroll: await scroll(m.dom) });
    m.destroy(); calls.length = 0;
  }
}

async function bench() {
  const [big, ipc5] = await load("big"); const [line, ipc3] = await load("oneline"); const [mb, ipc1] = await load("1mb");
  await report("samples", { big: big.length, ipc5, line: line.length, ipc3, mb: mb.length, ipc1 });
  await openFile("1mb-colors", mb, [javascript()]);
  await openFile("5mb-plain", big, []);
  await openFile("5mb-colors", big, [javascript()]);
  await openFile("5mb-plain-wrap", big, [EditorView.lineWrapping]);
  await openFile("3mb-one-line-plain", line, []);
  await openFile("3mb-one-line-plain-wrap", line, [EditorView.lineWrapping]);
  await openFile("3mb-one-line-colors", line, [javascript()]);
  await diffs();
}

await painted();
const mode = await invoke("ready", { agent: navigator.userAgent });
if (mode === "bench") { try { await bench(); } catch (e) { await report("error", { e: String(e.stack ?? e) }); } await invoke("quit"); }
