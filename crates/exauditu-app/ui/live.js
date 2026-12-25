import { h, button, meter } from "./dom.js";
import { mark, clock } from "./words.js";

const TYPES = { webhook: "Webhook", api: "API call", command: "Command" };
const ENDED = { fired: "", dismissed: "Dismissed", lapsed: "Nobody pressed Fire in time", withdrawn: "It was nothing after all" };

/** What became of each action: [word, its colour, action, type, the rest]. */
function results(d) {
  const done = d.results.map((r) => [!r.ok ? "Failed" : r.update === "correction" ? "Corrected" : "Fired", r.ok ? "ok" : "bad", r.action, TYPES[r.kind],
    r.summary === d.summary && d.results.length < 2 ? r.result : `${r.summary}, ${r.result}`]);
  const ran = new Set(d.results.map((r) => r.action));
  const rest = d.actions.filter((a) => !ran.has(a.action) || (a.does === "fired" && a.why)).map((a) => {
    if (a.does === "fired" && a.why) return ["Not corrected", "muted", a.action, null, a.why];
    // Until it is settled, it may still fire.
    if (a.does === "nothing" && !d.ended) return [d.settled ? "Not fired" : "Not yet", "muted", a.action, null, a.why || ""];
    if (d.ended && ENDED[d.ended.how]) return [ENDED[d.ended.how], "muted", a.action, null, ""];
    if (a.does === "wait" && !d.ended) return ["Waiting", "amb", a.action, null, "for a click"];
    return ["Firing", "muted", a.action, null, ""];
  });
  return [...done, ...rest];
}

export default function live(app) {
  const [bar, level] = meter();
  const status = h("div", { class: "status" });
  const text = h("div", { class: "pane t" });
  const waiting = h("div");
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
  const said = (p, settled) => [...app.found.values()]
    .filter((d) => near(d, p) && d.settled === settled && d.update !== "withdrawn").map((d) => d.heard);

  const lines = new Map();
  function drawPhrase(p) {
    let line = lines.get(p.id);
    if (!line) {
      line = h("p");
      lines.set(p.id, line);
      text.append(line);
    }
    line.className = p.settled ? "" : "muted";
    // What may still change is marked too, more lightly.
    line.replaceChildren(...mark(p.text, said(p, true)).flatMap(([t, on]) => (on ? [h("span", { class: "hl" }, t)]
      : mark(t, said(p, false)).map(([u, early]) => (early ? h("span", { class: "early" }, u) : u)))));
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

  const sure = (d) => `confidence ${d.confidence.toFixed(2)}${d.settled ? "" : ", may still change"}`;

  const cards = new Map();

  /** A card stays where it is, with the same buttons, while what it is about grows surer: it
   *  must not move from under somebody's finger. A click means what the card says then. */
  function newCard(id) {
    const what = h("span", { class: "what" });
    const how = h("span", { class: "amb" });
    const about = h("div", { class: "sub muted" });
    const will = h("div", { class: "sub muted" });
    const buttons = h("div", { class: "sub btns" });
    let w = null;
    const answer = (command, args) => async () => {
      const all = buttons.querySelectorAll("button");
      all.forEach((b) => { b.disabled = true; });
      if (await app.try(command, { id, ...args() }) === undefined) all.forEach((b) => { b.disabled = false; });
    };
    const fire = (alternative) => answer("fire", () => ({ revision: w.revision, alternative }));
    const first = button("Fire", fire(null), true);
    const last = button("Dismiss", answer("dismiss", () => ({})));
    buttons.append(first, last);
    const others = [];
    return {
      el: h("div", { class: "item wait" }, h("div", { class: "row" }, what, how), about, will, buttons),
      draw(now) {
        w = now;
        what.textContent = w.summary;
        how.textContent = sure(w);
        about.textContent = `${app.title(w.plugin)} · heard "${w.heard}"${w.alternatives.length ? ` · or ${w.alternatives.join(", ")}` : ""}`;
        will.textContent = `Will fire: ${w.actions.join(", ")}`;
        w.alternatives.forEach((a, i) => {
          if (!others[i]) last.before(others[i] = button("", fire(i)));
          others[i].textContent = `Use ${a}`;
        });
        others.splice(w.alternatives.length).forEach((b) => b.remove());
      },
    };
  }

  const waitingLabel = h("div", { class: "lbl" }, "Waiting for you");
  function drawWaiting() {
    for (const [id, card] of cards) if (!app.waiting.has(id)) { card.el.remove(); cards.delete(id); }
    if (app.waiting.size) waiting.prepend(waitingLabel); else waitingLabel.remove();
    for (const [id, w] of app.waiting) {
      if (!cards.has(id)) {
        cards.set(id, newCard(id));
        waitingLabel.after(cards.get(id).el);
      }
      cards.get(id).draw(w);
    }
  }

  const items = new Map();
  function drawFound(d) {
    const lines = results(d);
    const item = h("div", { class: d.settled ? "item" : "item open" },
      h("div", { class: "row" }, h("span", { class: "what" }, d.summary), h("span", { class: "muted" }, clock(d.first))),
      h("div", { class: "sub muted" }, `${app.title(d.plugin)} · ${d.update === "withdrawn" ? "nothing after all" : sure(d)}`),
      h("div", { class: "sure", role: "presentation" }, h("i", { class: d.settled ? "settled" : "", style: `width:${Math.round(d.confidence * 100)}%` })),
      lines.map(([word, cls, action, type, more]) => h("div", { class: "sub" },
        h("span", { class: cls }, word), ` ${action} `, type && h("span", { class: "tag" }, type), type ? ` ${more}` : more && h("span", { class: "muted" }, more))),
      !d.actions.length && h("div", { class: "sub muted" }, "no action"));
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

  drawStatus(); drawText(); drawWaiting(); drawLog();
  return {
    el: h("div", {}, status, h("div", { class: "cols" }, text, h("div", { class: "pane live-side" }, waiting, log))),
    shown() { text.scrollTop = text.scrollHeight; },
    on(e) {
      if (e.type === "level") level(e.level);
      else if (e.type === "status") { drawStatus(); if (!app.phrases.size) drawText(); }
      else if (e.type === "began") { drawText(); drawWaiting(); drawLog(); }
      else if (e.type === "phrase") atEnd(() => (app.phrases.size === 1 ? drawText() : drawPhrase(e)));
      else if (e.type === "detection") {
        const found = app.found.get(e.id);
        if (!found || app.found.size === 1) drawLog(); else drawFound(found);
        atEnd(() => app.phrases.forEach((p) => { if (near(e, p)) drawPhrase(p); }));
      } else if (e.type === "action") { if (app.found.has(e.detection)) drawFound(app.found.get(e.detection)); }
      else if (e.type === "waiting" || e.type === "waiting_ended") {
        drawWaiting();
        log.querySelector(".lbl").style.marginTop = app.waiting.size ? "14px" : "0";
        const found = app.found.get(e.detection);
        if (found) drawFound(found);
      }
    },
  };
}
