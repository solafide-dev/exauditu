# The ExAuditu window

The desktop app: a window, a tray icon, and the installers. It is made with [Tauri](https://tauri.app); the window itself is plain HTML, CSS and JavaScript in `ui/`, with nothing to build.

- `src/backend.rs` is the only file that calls the rest of ExAuditu.
- `src/lib.rs` passes the window's questions to it, and runs the tray.
- `ui/api.js` is the only file that calls the app.

## Building it

On Linux it needs `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libasound2-dev libxdo-dev`. From the top of the repository, once:

```bash
scripts/fetch-sherpa-onnx.sh
scripts/fetch-ffmpeg.sh x86_64-unknown-linux-gnu   # or your own system's name
scripts/bundle-cli.sh
```

Then `cargo run -p exauditu-app`. To try it without a microphone, choose a recording under Audio; set `EXAUDITU_HOME` to a folder to leave your own settings alone.

The tests of the window's own code: `node --test crates/exauditu-app/ui-tests/words.test.js`.
