import { h, button } from "./dom.js";
import { megabytes } from "./words.js";

export default async function speech(app) {
  const el = h("div", { class: "pane narrow" });
  let now = await app.call("speech");

  async function again() { now = await app.call("speech"); draw(); }

  function engines() {
    const choices = [["auto", "Choose for me", "ExAuditu tries the engines on this computer and picks the best one that keeps up."],
      ...now.models.map((m) => [m.engine, m.name, m.about])];
    return choices.map(([id, name, about]) => {
      const model = now.models.find((m) => m.engine === id);
      const off = model && !model.built_in;
      return h("label", { class: "check item" },
        h("input", { type: "radio", name: "engine", value: id, checked: now.engine === id, disabled: off,
          onchange: async () => { await app.try("set_engine", { engine: id }); again(); } }),
        h("span", {}, h("span", { class: "what" }, name), h("span", { class: "sub muted", style: "display:block" }, off ? `${about} This copy of ExAuditu was built without it.` : about)));
    });
  }

  function check() {
    const c = now.choice;
    const doing = app.busy.check;
    return h("div", { class: "item" },
      h("div", { class: "row" },
        h("span", { class: "what" }, c ? `${c.engine_name} suits this computer` : "Not checked yet"),
        button(doing ? "Checking…" : c ? "Check again" : "Check this computer", () => app.try("check_computer"), !c)),
      h("div", { class: "sub muted" }, now.machine),
      doing ? h("div", { class: "sub" }, doing)
        : c ? [h("div", { class: "sub" }, c.reason), !c.keeps_up && h("div", { class: "sub amb" }, "A faster computer is needed to be sure of keeping up.")]
          : h("div", { class: "sub" }, "The check takes about a minute, after the speech models are downloaded. It is made once, by itself, the first time you press Start."));
  }

  function model(m) {
    const d = app.busy.downloads[m.engine];
    const percent = d ? Math.floor((d.have * 100) / d.all) : 0;
    return h("div", { class: "item" },
      h("div", { class: "row" }, h("span", { class: "what" }, m.name),
        m.present ? h("span", { class: "ok" }, "On this computer")
          : d ? h("span", { class: "muted" }, `${megabytes(d.have)} of ${megabytes(d.all)}`)
            : button(`Download, ${megabytes(m.size)}`, () => app.try("fetch_model", { engine: m.engine }))),
      d && h("div", { class: "progress", role: "progressbar", "aria-valuenow": percent }, h("i", { style: `width:${percent}%` })),
      h("div", { class: "sub muted" }, m.title),
      h("div", { class: "sub" }, m.notice, "."),
      h("div", { class: "sub muted" }, `${m.licence}. From ${m.source}`),
      h("details", { class: "sub" }, h("summary", {}, "Read the licence"),
        h("pre", { class: "small", style: "white-space:pre-wrap;max-height:260px;overflow:auto" }, m.licence_text)));
  }

  function draw() {
    // Keep a licence open, and the page where it is, while a download moves.
    const open = [...el.querySelectorAll("details")].map((d) => d.open);
    el.replaceChildren(
      h("div", { class: "section" }, h("div", { class: "lbl" }, "Engine"), engines()),
      h("div", { class: "section" }, h("div", { class: "lbl" }, "This computer"), check()),
      h("div", { class: "section" }, h("div", { class: "lbl" }, "Speech models"),
        h("p", { class: "small muted" }, "The engine needs its model on this computer. It is downloaded once. By using a model you accept its licence."),
        now.models.map(model)));
    el.querySelectorAll("details").forEach((d, i) => { d.open = open[i] || false; });
  }

  draw();
  return {
    el,
    on(e) {
      if (e.type === "check" || e.type === "download") {
        if (e.over || (e.type === "check" && !e.doing)) again(); else draw();
      }
    },
  };
}
