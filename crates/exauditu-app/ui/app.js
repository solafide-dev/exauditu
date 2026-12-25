import { call, follow } from "./api.js";
import { h } from "./dom.js";
import live from "./live.js";
import plugins from "./plugins.js";
import audio from "./audio.js";
import speech from "./speech.js";
import settings from "./settings.js";

const places = { live, plugins, audio, speech, settings };
const $ = (id) => document.getElementById(id);

/** What the window knows. The places read it; events change it. */
const app = {
  status: { state: "stopped", source: "", engine: "", version: "" },
  phrases: new Map(),
  found: new Map(),
  waiting: new Map(),
  busy: { check: null, downloads: {} },
  call,
  say,
  /** Call the program, and show what went wrong if it did. */
  async try(command, args) {
    try {
      const answer = await call(command, args);
      if ($("note-word").className === "bad") say(null);
      return answer === null ? true : answer;
    } catch (e) {
      say(e.message, "Problem");
      return undefined;
    }
  },
  show,
  titles: {},
  /** A plugin's name, for a person. */
  title: (name) => app.titles[name] || name,
};

/** The strip under the tabs: a problem in red, something to know in amber. */
function say(text, word = "Note") {
  $("note").hidden = !text;
  $("note-word").textContent = word;
  $("note-word").className = word === "Problem" ? "bad" : "amb";
  $("note-text").textContent = text || "";
}

let here = null;
let turn = 0;

/** Draw the place in the address: #plugins, or #plugins/bible/2 for one of its actions. */
async function show() {
  const [name, ...rest] = location.hash.slice(1).split("/").map(decodeURIComponent);
  const id = places[name] ? name : "live";
  const mine = ++turn;
  for (const tab of document.querySelectorAll(".tab")) {
    const on = tab.hash === `#${id}`;
    tab.classList.toggle("on", on);
    if (on) tab.setAttribute("aria-current", "page"); else tab.removeAttribute("aria-current");
  }
  here?.leave?.();
  here = null;
  let drawn;
  try {
    drawn = await places[id](app, rest);
  } catch (e) {
    say(e.message, "Problem");
    drawn = { el: h("div", { class: "pane muted" }, "This could not be shown.") };
  }
  // Another place was opened meanwhile.
  if (mine !== turn) return drawn.leave?.();
  here = drawn;
  $("crumb").textContent = drawn.crumb || "";
  $("place").replaceChildren(drawn.el);
  drawn.shown?.();
}

function take(event) {
  switch (event.type) {
    case "status": app.status = event; break;
    case "began": app.phrases.clear(); app.found.clear(); app.waiting.clear(); break;
    case "phrase": keep(app.phrases, event); break;
    case "detection": {
      // A later report takes the place of the one before, and keeps what was done about it.
      const before = app.found.get(event.id);
      const found = { ...event, results: before?.results || [], ended: before?.ended, first: before?.first || event.at };
      // One that was nothing after all is only of interest if something was done about it.
      if (event.update === "withdrawn" && !found.results.length && event.no_action) app.found.delete(event.id);
      else keep(app.found, found);
      break;
    }
    case "action": {
      const found = app.found.get(event.detection);
      if (!found) return;
      found.results.push(event);
      break;
    }
    case "waiting": app.waiting.set(event.id, event); break;
    case "waiting_ended": {
      const found = app.found.get(event.detection);
      if (found) found.ended = event;
      app.waiting.delete(event.id);
      break;
    }
    case "note": say(event.text, event.problem ? "Problem" : "Note"); break;
    case "problem": say([event.plugin, event.action, event.text].filter(Boolean).join(": "), "Problem"); break;
    case "check": app.busy.check = event.doing; break;
    case "download":
      if (event.over) delete app.busy.downloads[event.engine];
      else app.busy.downloads[event.engine] = event;
      break;
  }
  here?.on?.(event);
}

/** Keep the last few hundred, so that a long day does not fill the memory. */
function keep(map, event) {
  map.set(event.id, event);
  if (map.size > 500) map.delete(map.keys().next().value);
}

$("note-close").onclick = () => say(null);
window.addEventListener("hashchange", show);
await follow(take);
const now = await app.try("snapshot");
if (now) {
  app.titles = now.titles;
  now.events.forEach(take);
  $("version").textContent = `v${now.version}`;
}
await show();
