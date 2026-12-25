import { h, button, tick } from "./dom.js";

export default async function settings(app) {
  const kept = await app.call("general");
  const el = h("div", { class: "pane narrow" });

  async function save(change) {
    const before = { ...kept };
    Object.assign(kept, change);
    if (!(await app.try("set_general", { general: kept }))) Object.assign(kept, before);
    draw();
  }

  const log = (change) => save({ log: { ...kept.log, ...change } });

  function draw() {
    el.replaceChildren(
      h("div", { class: "section stack" }, h("div", { class: "lbl" }, "Starting"),
        tick("Start ExAuditu with the computer", kept.open_at_login, (v) => save({ open_at_login: v }),
          "It opens quietly, as an icon beside the clock."),
        tick("Start listening when ExAuditu opens", kept.listen_on_open, (v) => save({ listen_on_open: v }))),
      h("div", { class: "section stack" }, h("div", { class: "lbl" }, "Logs"),
        h("label", { class: "line" }, "Keep logs for",
          h("input", { class: "in num", type: "number", min: 0, max: 3650, value: kept.log.keep_days,
            onchange: (e) => log({ keep_days: Math.max(0, Math.min(3650, Math.round(Number(e.target.value)) || 0)) }) }), "days"),
        h("div", { class: "hint muted" }, "0 keeps them always."),
        h("div", { class: "hint muted" }, "Each time you listen, a log is kept of what the plugins noticed and what was fired."),
        h("div", { class: "hint muted" }, `They are in ${kept.logs_folder}`)),
      h("div", { class: "section stack" }, h("div", { class: "lbl" }, "Transcript"),
        tick("Save the transcript", kept.log.save_transcript, (v) => log({ save_transcript: v }),
          "Everything heard, as a text file for each time you listen. Off, the words are gone when ExAuditu closes."),
        kept.log.save_transcript && h("div", { class: "line" }, h("span", { class: "in" }, kept.log.transcript_folder || kept.logs_folder),
          button("Choose…", async () => {
            const folder = await app.try("choose_folder");
            if (typeof folder === "string") log({ transcript_folder: folder });
          }))),
      h("div", { class: "section" }, h("div", { class: "lbl" }, "Settings file"),
        h("div", { class: "small muted" }, `Everything set in this window is kept in ${kept.settings_file}`)));
  }

  draw();
  return { el };
}
