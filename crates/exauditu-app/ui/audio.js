import { h, button, segments, select, meter } from "./dom.js";

export default async function audio(app) {
  const kept = await app.call("audio");
  const devices = await app.call("devices").catch((e) => { app.say(e.message, "Problem"); return []; });
  const [bar, level] = meter(true);
  const form = h("div", { class: "form" });
  const heard = h("div", { class: "hint muted" });

  async function save(change) {
    Object.assign(kept, change);
    if (await app.try("set_audio", { audio: kept })) {
      if (app.status.state !== "stopped") app.say("The new sound is used the next time you press Start.");
      watch();
    }
  }
  /** Move the meter on this page, whether or not ExAuditu is listening. */
  async function watch() {
    level(0);
    const ready = kept.source === "input" || (kept.source === "file" ? kept.file : kept.stream);
    heard.textContent = "";
    if (!ready) return;
    try {
      heard.textContent = await app.call("meter", { on: true });
    } catch (e) { heard.textContent = `No level: ${e.message}`; }
  }

  function draw() {
    const row = (label, ...what) => [h("span", {}, label), h("div", {}, ...what)];
    const missing = kept.input && !devices.some((d) => d.name === kept.input);
    const device = devices.find((d) => (kept.input ? d.name === kept.input : d.default));
    const channels = device ? device.channels : 0;
    form.replaceChildren(...[
      row("Listen to", segments("Listen to", [["input", "A sound input"], ["file", "A file"], ["stream", "A stream"]],
        kept.source, (source) => { save({ source }); draw(); })),
      kept.source === "input" && [
        row("Sound input",
          select("Sound input", [
            ["", `The computer's usual input${devices.find((d) => d.default) ? ` (${devices.find((d) => d.default).name})` : ""}`],
            ...devices.map((d) => [d.name, d.name]),
            ...(missing ? [[kept.input, `${kept.input} (not found)`]] : []),
          ], kept.input || "", (input) => { save({ input: input || null, channel: null }); draw(); }, "in plain"),
          h("div", { class: "hint muted" }, devices.length
            ? "A microphone, or the feed from the sound desk."
            : "This computer has no sound input that ExAuditu can see. Plug one in, then open this page again.")),
        (channels > 1 || kept.channel) && row("Channel",
          select("Channel", [["", "All, mixed together"], ...Array.from({ length: Math.max(channels, kept.channel || 0) }, (_, i) => [String(i + 1), `Only channel ${i + 1}`])],
            String(kept.channel || ""), (c) => save({ channel: c ? Number(c) : null })),
          h("div", { class: "hint muted" }, "If the sound desk sends each microphone as a channel of its own, choose the preacher's.")),
      ],
      kept.source === "file" && row("File",
        h("div", { class: "line" },
          h("input", { class: "in", value: kept.file || "", placeholder: "No file chosen", "aria-label": "File", onchange: (e) => save({ file: e.target.value.trim() || null }) }),
          button("Choose…", async () => {
            const file = await app.try("choose_file");
            if (typeof file === "string") { await save({ file }); draw(); }
          })),
        h("div", { class: "hint muted" }, "A recording, in any common format. It is heard at the pace it was spoken.")),
      kept.source === "stream" && row("Address",
        h("input", { class: "in", value: kept.stream || "", placeholder: "https://example.org/live.m3u8", "aria-label": "Address", onchange: (e) => save({ stream: e.target.value.trim() || null }) }),
        h("div", { class: "hint muted" }, "An internet address: HTTP audio, HLS, RTMP, RTSP or SRT. If the stream drops, ExAuditu connects again.")),
      row("Level", bar, heard),
    ].flat(3).filter(Boolean));
  }

  draw();
  return {
    el: h("div", { class: "pane narrow" }, form),
    shown: watch,
    leave() { app.call("meter", { on: false }).catch(() => {}); },
    on(e) { if (e.type === "level") level(e.level); },
  };
}
