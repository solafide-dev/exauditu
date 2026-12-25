// Small functions on text, with no window needed. Tested in words.test.js.

const plain = (word) => word.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

/** Cut `text` into [words, marked] pieces, marking where each of `heard` was said. */
export function mark(text, heard) {
  const tokens = [...text.matchAll(/\S+/g)].map((m) => ({ word: plain(m[0]), from: m.index, to: m.index + m[0].length }));
  const on = new Array(tokens.length).fill(false);
  for (const h of heard) {
    const want = h.split(/\s+/).map(plain).filter(Boolean);
    if (!want.length) continue;
    for (let i = 0; i + want.length <= tokens.length; i++) {
      if (want.every((w, k) => tokens[i + k].word === w)) on.fill(true, i, i + want.length);
    }
  }
  const out = [];
  let at = 0;
  for (let i = 0; i < tokens.length; i++) {
    if (!on[i]) continue;
    let last = i;
    while (on[last + 1]) last++;
    if (tokens[i].from > at) out.push([text.slice(at, tokens[i].from), false]);
    out.push([text.slice(tokens[i].from, tokens[last].to), true]);
    at = tokens[last].to;
    i = last;
  }
  if (at < text.length) out.push([text.slice(at), false]);
  return out;
}

/** "Name: value" lines, as pairs. A line without a colon is an error. */
export function headerLines(text) {
  return text.split("\n").filter((l) => l.trim()).map((l) => {
    const i = l.indexOf(":");
    if (i < 1) throw new Error(`"${l.trim()}" is not a header. Write it as Name: value`);
    return [l.slice(0, i).trim(), l.slice(i + 1).trim()];
  });
}

/** What was typed, as the kind of value a detail holds. */
export function typed(kind, text) {
  if (kind === "number" && text !== "" && !Number.isNaN(Number(text))) return Number(text);
  if (kind === "bool") return /^(yes|true)$/i.test(text);
  return text;
}

export const megabytes = (bytes) => `${Math.round(bytes / 1e6)} MB`;

export const clock = (at) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23" });

const TYPES = { webhook: "Webhook", api: "API call", command: "Command" };
const ENDED = { dismissed: "Dismissed", lapsed: "Nobody pressed Fire in time", withdrawn: "It was nothing after all" };

/** What became of each action of a detection: [word, its colour, action, type, the rest]. */
export function results(d) {
  const done = d.results.map((r) => [!r.ok ? "Failed" : r.update === "correction" ? "Corrected" : "Fired", r.ok ? "ok" : "bad", r.action, TYPES[r.kind],
    r.summary === d.summary && d.results.length < 2 ? r.result : `${r.summary}, ${r.result}`]);
  const ran = new Set(d.results.map((r) => r.action));
  const rest = d.actions.filter((a) => !ran.has(a.action) || (a.does === "fired" && a.why)).map((a) => {
    const ended = d.ended && ENDED[d.ended.how];
    if (a.does === "fired" && a.why) return ["Not corrected", "muted", a.action, null, a.why];
    if (a.does === "wait" && !d.ended) return ["Waiting", "amb", a.action, null, "for a click"];
    if (ended && (a.does === "wait" || a.why === "it was let go")) return [ended, "muted", a.action, null, ""];
    // Until it is settled, it may still fire.
    if (a.does === "nothing") return [d.settled ? "Not fired" : "Not yet", "muted", a.action, null, a.why || ""];
    return ["Firing", "muted", a.action, null, ""];
  });
  return [...done, ...rest];
}
