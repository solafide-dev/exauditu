// The one place the window talks to the program.
const tauri = window.__TAURI__;

/** Ask the program to do something. A refusal is an Error in plain words. */
export async function call(command, args) {
  try {
    return await tauri.core.invoke(command, args);
  } catch (e) {
    throw e instanceof Error ? e : new Error(String(e));
  }
}

/** Be told what happens: `on` gets each event as it comes. */
export const follow = (on) => tauri.event.listen("exauditu", (e) => on(e.payload));
