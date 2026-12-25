/** Make an element: h("p", { class: "muted", onclick }, "text", child). */
export function h(tag, props, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props || {})) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith("on")) el.addEventListener(key.slice(2), value);
    else if (key === "value" || key === "checked") el[key] = value;
    else el.setAttribute(key, value === true ? "" : value);
  }
  el.append(...children.flat(3).filter((c) => c !== undefined && c !== null && c !== false));
  return el;
}

export const button = (text, onclick, main) =>
  h("button", { type: "button", class: main ? "btn p" : "btn", onclick }, text);

let names = 0;

/** A row of choices, one of them on. `options` are [value, words, maybe an extra]. */
export function segments(label, options, value, onchange) {
  const name = `seg-${++names}`;
  return h("div", { class: "seg", role: "radiogroup", "aria-label": label },
    options.map(([v, words]) => h("label", {},
      h("input", { type: "radio", name, value: v, checked: v === value, onchange: () => onchange(v) }),
      h("span", {}, words))));
}

export const select = (label, options, value, onchange, cls = "in short") =>
  h("select", { class: cls, "aria-label": label, onchange: (e) => onchange(e.target.value) },
    options.map(([v, words]) => h("option", { value: v, selected: v === value }, words)));

export const tick = (words, checked, onchange, hint) => h("div", {},
  h("label", { class: "check" },
    h("input", { type: "checkbox", checked, onchange: (e) => onchange(e.target.checked) }),
    h("span", {}, words)),
  hint && h("div", { class: "hint muted" }, hint));

/** A meter, and the function that moves it. The level is the loudest sample, 0 to 1. */
export function meter(wide) {
  const fill = h("i");
  const el = h("span", { class: wide ? "meter wide" : "meter", role: "img", "aria-label": "How loud the sound is" }, fill);
  return [el, (level) => {
    const db = level > 0 ? 20 * Math.log10(level) : -60;
    fill.style.width = `${Math.max(0, Math.min(100, (db + 60) / 0.6))}%`;
    fill.className = db > -1 ? "hot" : "";
  }];
}
