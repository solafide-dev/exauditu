import { h, button, segments, select, tick } from "./dom.js";
import { headerLines, typed } from "./words.js";

const TYPES = [["webhook", "Webhook"], ["api", "API call"], ["command", "Command"]];
const TYPE_HINT = {
  webhook: "Sends every detail of what was noticed to an address, as JSON.",
  api: "Sends a web request that you write yourself.",
  command: "Runs a program on this computer. Every detail is also given to it as JSON on standard input.",
};
const typeName = (t) => TYPES.find(([v]) => v === t)[1];

/** #plugins shows them all; #plugins/bible/action/<name> one action; #plugins/bible/new a new one. */
export default async function plugins(app, [plugin, what, action]) {
  const all = await app.call("plugins");
  const found = all.find((p) => p.name === plugin);
  if (found && what === "new") return editor(app, found, null);
  const kept = what === "action" && found?.actions.find((a) => a.name === action);
  return kept ? editor(app, found, kept) : list(app, all);
}

function list(app, all) {
  if (!all.length) return { el: h("div", { class: "pane muted" }, "This copy of ExAuditu has no plugins.") };
  return { el: h("div", {}, all.map((p) => card(app, p))) };
}

function firing(a) {
  const when = { auto: "fires by itself", above: `fires from ${a.confidence.toFixed(2)}`, ask: "waits for a click" }[a.fire];
  const only = Object.entries(a.only || {}).map(([k, v]) => `${k} is ${v}`);
  return [when, a.corrections === false && "sends no corrections", only.length && `only when ${only.join(" and ")}`].filter(Boolean).join(", ");
}

function card(app, p) {
  const settings = () => p.values;
  const set = (name) => async (value) => {
    const values = { ...settings(), [name]: value };
    if (!(await app.try("set_plugin", { plugin: p.name, settings: values }))) return false;
    p.values = values;
    return true;
  };
  const base = `#plugins/${encodeURIComponent(p.name)}`;
  return h("section", { class: "pane narrow" },
    h("div", { class: "row" }, h("span", { class: "what title" }, p.title),
      tick("On", p.enabled, async (on) => { await app.try("enable_plugin", { plugin: p.name, on }); app.show(); })),
    h("p", { class: "muted" }, p.description),
    p.problems.map((x) => h("p", { class: "bad small" }, x.action ? `${x.action}: ${x.text}` : x.text)),
    h("div", { class: "lbl" }, "Settings"),
    p.settings.length
      ? h("div", { class: "form" }, p.settings.map((o) => setting(app, o, p.values[o.name] ?? o.default, set(o.name))))
      : h("div", { class: "muted small" }, "Nothing to set."),
    h("div", { class: "lbl" }, "Actions"),
    p.actions.length ? p.actions.map((a) => h("div", { class: "item" },
      h("div", { class: "row" },
        h("span", {}, h("span", { class: "what" }, a.name), " ", h("span", { class: "tag" }, typeName(a.type))),
        h("a", { class: "btn", href: `${base}/action/${encodeURIComponent(a.name)}` }, "Change")),
      h("div", { class: "sub muted" }, firing(a))))
      : h("p", { class: "muted small" }, "With no action, what this plugin notices is only written in the log."),
    h("a", { class: "btn", href: `${base}/new` }, "Add an action"),
    h("details", {}, h("summary", {}, "The details it offers to actions"),
      h("table", {}, h("tr", {}, h("th", {}, "Detail"), h("th", {}, "What it is"), h("th", {}, "For example")),
        p.fields.map((f) => h("tr", {}, h("td", {}, f.name), h("td", {}, f.description), h("td", {}, String(f.example)))))));
}

/** One setting of a plugin, drawn by its kind. `set` is given each new value. */
function setting(app, o, value, set) {
  const hint = o.description && h("div", { class: "hint muted" }, o.description);
  const row = (...what) => [h("span", {}, o.title), h("div", {}, what, hint)];
  const example = Array.isArray(o.example) ? o.example.join("\n") : typeof o.example === "object" ? "" : String(o.example ?? "");
  switch (o.kind.type) {
    case "switch": return [h("span"), tick(o.title, value, set, o.description)];
    case "choice": return row(select(o.title, o.kind.of.map((c) => [c.value, c.title]), value, set, "in plain"));
    case "number": return row(h("input", { class: "in num", type: "number", min: o.kind.min, max: o.kind.max, step: o.kind.max <= 1 ? 0.05 : 1, value, "aria-label": o.title,
      onchange: (e) => { if (e.target.value !== "") set(Number(e.target.value)); } }));
    case "file": {
      const box = h("input", { class: "in", value, placeholder: example, "aria-label": o.title, onchange: (e) => set(e.target.value.trim()) });
      return row(h("div", { class: "line" }, box, button("Choose…", async () => {
        const file = await app.try("choose_file");
        if (typeof file === "string") { box.value = file; set(file); }
      })));
    }
    case "lines": return row(h("textarea", { class: "in", rows: 2, value: (value || []).join("\n"), placeholder: example, "aria-label": `${o.title}, one to a line`,
      onchange: (e) => set(e.target.value.split("\n").map((l) => l.trim()).filter(Boolean)) }));
    case "list": return [h("span", {}, o.title), many(app, o, value || [], set, hint)];
    default: return row(h("input", { class: "in", value, placeholder: example, "aria-label": o.title, onchange: (e) => set(e.target.value) }));
  }
}

/** A setting that is a list of things, each with settings of its own. It is saved as a
 *  whole, because a new one is not right until it is filled in. */
function many(app, o, value, set, hint) {
  const items = structuredClone(value);
  const el = h("div");
  const save = button("Save", async () => { if (await set(items)) app.show(); }, true);
  const changed = () => { save.hidden = false; };
  save.hidden = true;
  function draw() {
    el.replaceChildren(...items.map((item, i) => h("div", { class: "item" },
      h("div", { class: "form small-form" }, o.kind.of.map((s) => setting(app, s, item[s.name] ?? s.default, (v) => { item[s.name] = v; changed(); }))),
      h("div", { class: "sub btns" }, h("span", { class: "push" }, button("Remove", () => { items.splice(i, 1); changed(); draw(); }))))),
      h("div", { class: "btns" }, button("Add another", () => { items.push({}); changed(); draw(); }), save), hint || "");
  }
  draw();
  return el;
}

// A new action, as `Action::default()` in the core.
const BLANK = { name: "", type: "webhook", url: "", secret: "", secret_header: "X-ExAuditu-Secret", method: "POST", headers: {}, body: "",
  program: "", args: [], folder: "", fire: "above", confidence: 0.85, corrections: true, only: {}, quiet: 5, time_limit: 10 };

/** Add an action (`kept` is null), or change one. */
function editor(app, plugin, kept) {
  const a = { ...structuredClone(BLANK), ...structuredClone(kept || {}) };
  let headers = Object.entries(a.headers).map(([k, v]) => `${k}: ${v}`).join("\n");
  let only = Object.entries(a.only).map(([k, v]) => [k, String(v)]);
  let last = null; // the box a detail goes into when its name is clicked
  const form = h("div", { class: "form pane narrow" });
  const result = h("div", { class: "small", role: "status" });
  const back = () => { location.hash = "#plugins"; };

  const row = (label, what, hint) => [h("span", {}, label), h("div", {}, what, hint && h("div", { class: "hint muted" }, hint))];
  const box = (key, label, placeholder, tag = "input") => h(tag, { class: "in", value: a[key], placeholder, "aria-label": label,
    oninput: (e) => { a[key] = e.target.value; }, onfocus: (e) => { last = e.target; } });
  const number = (key, label, min, max, step) => h("input", { class: "in num", type: "number", min, max, step, value: a[key], "aria-label": label,
    oninput: (e) => { if (e.target.value !== "") a[key] = Number(e.target.value); } });

  const field = (name) => plugin.fields.find((f) => f.name === name);

  /** The action as it stands, or an Error that says what is missing. */
  function read() {
    if (!a.name.trim()) throw new Error("Give the action a name.");
    if (a.type === "command" ? !a.program.trim() : !a.url.trim()) throw new Error(a.type === "command" ? "Choose the program to run." : "Give the address to send to.");
    // Only what this type uses, so nothing hidden is kept.
    const uses = { webhook: ["url", "secret", "secret_header"], api: ["url", "method", "body"], command: ["program", "args", "folder"] }[a.type];
    const out = Object.fromEntries(["type", "fire", "confidence", "corrections", "quiet", "time_limit", ...uses].map((k) => [k, a[k]]));
    if (a.type === "api") out.headers = Object.fromEntries(headerLines(headers));
    out.only = Object.fromEntries(only.filter(([k, v]) => k && v.trim()).map(([k, v]) => [k, typed(field(k)?.kind, v.trim())]));
    return { ...out, name: a.name.trim() };
  }
  async function send(command, more) {
    let action;
    try { action = read(); } catch (e) { result.className = "small bad"; result.textContent = e.message; return undefined; }
    return app.try(command, { plugin: plugin.name, action, ...more });
  }

  function insert(name) {
    if (!last?.isConnected) last = form.querySelector("[data-first]") || form.querySelector(".in");
    last.setRangeText(`{{${name}}}`, last.selectionStart ?? last.value.length, last.selectionEnd ?? last.value.length, "end");
    last.dispatchEvent(new Event("input"));
    last.focus();
  }

  const byType = {
    webhook: () => [
      row("Address", box("url", "Address", "http://192.168.1.20:8080/heard")),
      row("Secret", h("div", { class: "line" }, box("secret", "The secret", "None"), box("secret_header", "The header it is sent in", "X-ExAuditu-Secret")),
        "Only if the other side asks for one: the secret, and the header it is sent in."),
    ],
    api: () => [
      row("Address", h("div", { class: "line" },
        select("Method", ["GET", "POST", "PUT", "PATCH", "DELETE"].map((m) => [m, m]), a.method, (m) => { a.method = m; }),
        box("url", "Address", "http://192.168.1.20:8080/verse"))),
      row("Headers", h("textarea", { class: "in", rows: 2, value: headers, placeholder: "Content-Type: application/json", "aria-label": "Headers, one to a line",
        oninput: (e) => { headers = e.target.value; }, onfocus: (e) => { last = e.target; } }), "One to a line."),
      row("Body", box("body", "Body", `{"ref": "{{${plugin.fields[0]?.name || "heard"}}}"}`, "textarea")),
    ],
    command: () => [
      row("Program", h("div", { class: "line" }, box("program", "Program", "C:/church/hymn.exe"), button("Choose…", async () => {
        const file = await app.try("choose_file");
        if (typeof file === "string") { a.program = file; draw(); }
      }))),
      row("Arguments", h("textarea", { class: "in", rows: 2, "data-first": true, value: a.args.join("\n"), placeholder: `--what\n{{${plugin.fields[0]?.name || "heard"}}}`, "aria-label": "Arguments, one to a line",
        oninput: (e) => { a.args = e.target.value.split("\n").filter((l) => l !== ""); }, onfocus: (e) => { last = e.target; } }), "One to a line. Each is passed exactly as it is."),
      row("Folder", box("folder", "Folder to run it in", "The program's own folder")),
    ],
  };

  function draw() {
    const names = [["", "always"], ...plugin.fields.map((f) => [f.name, f.name])];
    if (!only.length) only = [["", ""]];
    form.replaceChildren(...[
      row("Name", h("input", { class: "in plain", value: a.name, placeholder: "Such as: tell the slides computer", "aria-label": "Name", oninput: (e) => { a.name = e.target.value; } })),
      row("Type", segments("Type", TYPES, a.type, (t) => { a.type = t; draw(); }), TYPE_HINT[a.type]),
      byType[a.type](),
      row("Details you can use", h("div", { class: "chips", style: "margin-top:0" },
        plugin.fields.map((f) => h("span", { title: `${f.description} For example: ${f.example}`, role: "button", tabindex: 0,
          // Keep the box being written in, so the detail goes where the cursor is.
          onmousedown: (e) => e.preventDefault(), onclick: () => insert(f.name),
          onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); insert(f.name); } } }, `{{${f.name}}}`))),
        "Click one to put it in."),
      row("When to fire", segments("When to fire", [["auto", "Automatically"], ["above", ["Only above ", a.fire === "above" ? "" : a.confidence.toFixed(2)]], ["ask", "Wait for a click"]], a.fire, (f) => { a.fire = f; draw(); }),
        { auto: "At once, however sure the plugin is.", above: "As soon as the plugin is this sure. Lower is sooner, and more often has to be corrected. 1 waits until it is certain.", ask: "It waits at the top of Live for a minute, for you to press Fire." }[a.fire]),
      a.fire === "above" && row("How sure", number("confidence", "How sure", 0, 1, 0.05)),
      [h("span"), tick("Send corrections", a.corrections, (on) => { a.corrections = on; },
        "If what it fired for turns out to be something else, such as John 3:16 and not John 3, it fires again with that.")],
      row("Only when", h("div", { class: "stack" }, only.map((pair, i) => h("div", { class: "line" },
        select("Detail", names, pair[0], (v) => { pair[0] = v; if (!v) { only.splice(i, 1); } draw(); }),
        pair[0] && ["is", h("input", { class: "in", value: pair[1], placeholder: String(field(pair[0])?.example ?? ""), "aria-label": "Its value", oninput: (e) => { pair[1] = e.target.value; } })],
        pair[0] && i === only.length - 1 && button("And…", () => { only.push(["", ""]); draw(); }))))),
      row("Not again for", h("div", { class: "line" }, number("quiet", "Quiet time in seconds", 0, 3600, 1), "seconds"), "The same thing noticed again within this time does not fire it again."),
      row("Give up after", h("div", { class: "line" }, number("time_limit", "Time limit in seconds", 1, 300, 1), "seconds")),
      [h("span"), h("div", { class: "btns" },
        button(`Test with ${plugin.example.summary}`, test),
        button("Save", async () => { if (await send("save_action", { replaces: kept ? kept.name : null })) back(); }, true),
        button("Cancel", back),
        kept && h("span", { class: "push" }, button("Remove", async () => { if (await app.try("remove_action", { plugin: plugin.name, name: kept.name })) back(); })))],
      [h("span"), result],
    ].flat(4).filter(Boolean));
  }

  async function test(e) {
    e.target.disabled = true;
    result.className = "small muted";
    result.textContent = "Firing…";
    const answer = await send("test_action");
    e.target.disabled = false;
    if (answer) {
      result.className = answer.ok ? "small ok" : "small bad";
      result.textContent = `${answer.ok ? "Fired" : "Failed"}: ${answer.result}`;
    } else if (result.textContent === "Firing…") result.textContent = "";
  }

  draw();
  return { el: form, crumb: `${plugin.title} › Actions › ${kept ? kept.name : "New action"}` };
}
