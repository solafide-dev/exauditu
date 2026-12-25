import { h, button, meter } from "./dom.js";
import { mark, clock } from "./words.js";

const TYPES = { webhook: "Webhook", api: "API call", command: "Command" };
const ENDED = { fired: "", dismissed: "Dismissed", lapsed: "Nobody pressed Fire in time" };

/** What became of each action: [word, its colour, action, type, the rest]. */
function results(d) {
  const done = d.results.map((r) => [r.ok ? "Fired" : "Failed", r.ok ? "ok" : "bad", r.action, TYPES[r.kind],
    r.summary === d.summary ? r.result : `${r.summary}, ${r.result}`]);
  const ran = new Set(d.results.map((r) => r.action));
  const rest = d.actions.filter((a) => !ran.has(a.action)).map((a) => {
    if (a.does === "nothing") return ["Not fired", "muted", a.action, null, a.why || ""];
    if (a.does === "wait" && !d.ended) return ["Waiting", "amb", a.action, null, "for a click"];
    if (a.does === "wait" && ENDED[d.ended.how]) return [ENDED[d.ended.how], "muted", a.action, null, ""];
    return ["Firing", "muted", a.action, null, ""];
  });
  return [...done, ...rest];
}

export default function live(app) {
  const [bar, level] = meter();
  const status = h("div", { class: "status" });
  const text = h("div", { class: "pane t" });
  const waiting = h("div");
  const hearing = h("div", { class: "hearing muted" });
  const log = h("div");

  function drawStatus() {
    const s = app.status;
    const on = s.state === "listening";
    const words = { stopped: "Stopped", starting: s.doing || "Getting ready", stopping: "Stopping", listening: "Listening" }[s.state];
    status.replaceChildren(
      h("span", {}, h("span", { class: on ? "dot live" : "dot" }), h("b", {}, words)),
      h("span", { class: "muted" }, s.source),
      on ? bar : "",
      h("span", { class: "muted", title: s.reason || "" }, s.engine),
      h("span", { class: "push" }, s.state === "stopped"
        ? button("Start", () => app.try("start"), true)
        : button("Stop", () => app.try("stop"))));
    if (!on) level(0);
  }

  // What was heard in a phrase, to mark it in the words.
  const near = (d, p) => d.start <= p.end + 1 && d.end >= p.start - 1;
  const said = (p) => [...app.found.values()]
    .filter((d) => near(d, p)).map((d) => d.heard);

  let guessed = null;
  function drawHearing() {
    hearing.textContent = app.hearing ? `Hearing: ${app.hearing.summary}…` : "";
    // Mark it in the words, and unmark the one before.
    for (const g of [guessed, app.hearing]) if (g) app.phrases.forEach((p) => { if (near(g, p)) drawPhrase(p); });
    guessed = app.hearing;
  }

  const lines = new Map();
  function drawPhrase(p) {
    let line = lines.get(p.id);
    if (!line) {
      line = h("p");
      lines.set(p.id, line);
      text.append(line);
    }
    line.className = p.settled ? "" : "muted";
    const guess = app.hearing && near(app.hearing, p) ? [app.hearing.heard] : [];
    line.replaceChildren(...mark(p.text, said(p)).flatMap(([t, on]) => (on ? [h("span", { class: "hl" }, t)]
      : mark(t, guess).map(([u, early]) => (early ? h("span", { class: "early" }, u) : u)))));
  }

  function drawText() {
    lines.clear();
    text.replaceChildren(h("div", { class: "lbl" }, "Transcript"));
    if (!app.phrases.size) {
      text.append(h("p", { class: "muted" }, {
        stopped: "Press Start. The words appear here as they are spoken.",
        starting: "Listening begins in a moment. The first time takes longer, while the speech model is downloaded and tried.",
      }[app.status.state] || "Nothing has been said yet."));
    }
    app.phrases.forEach(drawPhrase);
  }

  /** Change the words, staying at the end unless the reader has scrolled up. */
  function atEnd(change) {
    const end = text.scrollHeight - text.scrollTop - text.clientHeight < 40;
    change();
    if (end) text.scrollTop = text.scrollHeight;
  }

  const sure = (c) => `confidence ${c.toFixed(2)}`;

  function drawWaiting() {
    const all = [...app.waiting.values()].reverse();
    waiting.replaceChildren(all.length ? h("div", { class: "lbl" }, "Waiting for you") : "");
    for (const w of all) {
      const answer = (command, args) => async (e) => {
        e.target.closest(".btns").querySelectorAll("button").forEach((b) => { b.disabled = true; });
        if (await app.try(command, { id: w.id, ...args }) === undefined) drawWaiting();
      };
      const others = w.alternatives.length ? ` · or ${w.alternatives.join(", ")}` : "";
      waiting.append(h("div", { class: "item wait" },
        h("div", { class: "row" }, h("span", { class: "what" }, w.summary), h("span", { class: "amb" }, sure(w.confidence))),
        h("div", { class: "sub muted" }, `${app.title(w.plugin)} · heard "${w.heard}"${others}`),
        h("div", { class: "sub muted" }, `Will fire: ${w.actions.join(", ")}`),
        h("div", { class: "sub btns" },
          button("Fire", answer("fire", { alternative: null }), true),
          w.alternatives.map((a, i) => button(`Use ${a}`, answer("fire", { alternative: i }))),
          button("Dismiss", answer("dismiss", {})))));
    }
  }

  const items = new Map();
  function drawFound(d) {
    const lines = results(d);
    const item = h("div", { class: "item" },
      h("div", { class: "row" }, h("span", { class: "what" }, d.summary), h("span", { class: "muted" }, clock(d.at))),
      h("div", { class: "sub muted" }, `${app.title(d.plugin)} · ${sure(d.confidence)}`),
      lines.map(([word, cls, action, type, more]) => h("div", { class: "sub" },
        h("span", { class: cls }, word), ` ${action} `, type && h("span", { class: "tag" }, type), type ? ` ${more}` : more && h("span", { class: "muted" }, more))),
      d.no_action && h("div", { class: "sub muted" }, "no action"));
    const old = items.get(d.id);
    if (old) old.replaceWith(item); else log.querySelector(".lbl").after(item);
    items.set(d.id, item);
  }

  function drawLog() {
    items.clear();
    log.replaceChildren(h("div", { class: "lbl", style: app.waiting.size ? "margin-top:14px" : "margin-top:0" }, "Log"));
    if (!app.found.size) log.append(h("div", { class: "empty" }, "What the plugins notice is listed here."));
    app.found.forEach(drawFound);
  }

  drawStatus(); drawText(); drawWaiting(); drawLog(); drawHearing();
  return {
    el: h("div", {}, status, h("div", { class: "cols" }, text, h("div", { class: "pane live-side" }, hearing, waiting, log))),
    shown() { text.scrollTop = text.scrollHeight; },
    on(e) {
      if (e.type === "level") level(e.level);
      else if (e.type === "status") { drawStatus(); drawHearing(); if (!app.phrases.size) drawText(); }
      else if (e.type === "hearing") atEnd(drawHearing);
      else if (e.type === "began") { drawText(); drawWaiting(); drawLog(); drawHearing(); }
      else if (e.type === "phrase") atEnd(() => (app.phrases.size === 1 ? drawText() : drawPhrase(e)));
      else if (e.type === "detection") {
        if (app.found.size === 1) drawLog(); else drawFound(app.found.get(e.id));
        atEnd(() => app.phrases.forEach((p) => { if (near(e, p)) drawPhrase(p); }));
      } else if (e.type === "action") drawFound(app.found.get(e.detection));
      else if (e.type === "waiting" || e.type === "waiting_ended") {
        drawWaiting();
        log.querySelector(".lbl").style.marginTop = app.waiting.size ? "14px" : "0";
        const found = app.found.get(e.detection);
        if (found) drawFound(found);
      }
    },
  };
}
