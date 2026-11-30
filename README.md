# AdvantageScope Modloader

A modular, non-forking modloader for [AdvantageScope](https://github.com/Mechanical-Advantage/AdvantageScope). Instead of maintaining a hard fork, this patches an official AdvantageScope installation to boot a lightweight loader shim first, exposing a bottom workspace switcher bar, a secure IPC bridge, and direct hooks into AdvantageScope's internal `MessagePort` channels.

## Repo Layout

```text
ascope-modloader/
├── loader/                  # Drop-in replacement for Contents/Resources/app/ (or resources/app/)
│   ├── package.json
│   ├── index.js             # Main-process bootstrap, mod scanner, MessagePort hook, UI injector
│   └── mod-preload.js       # contextBridge IPC bridge (window.__ascopeBridge)
├── mods/
│   ├── rio-log-manager/     # Port of 619 RIO Log Manager (SFTP sync, storage monitor, 1-click open)
│   └── example-mod/         # Minimal starter template for building new mods
└── scripts/
    └── patch-macos.sh       # Automated macOS dev patcher (fuses + shim + ad-hoc codesign)
```

## How It Works

1. **Electron Fuse Bypass:** Official AdvantageScope builds ship as an `app.asar` archive with `OnlyLoadAppFromAsar` and `EnableEmbeddedAsarIntegrityValidation` enabled. Patching disables those two fuses (and ad-hoc re-signs on macOS).
2. **Entrypoint Shim:** `app.asar` and `app.asar.unpacked` are renamed to `_app.asar` and `_app.asar.unpacked`, and `loader/` is placed at `Resources/app/`. Electron automatically boots `app/index.js` first.
3. **MessagePort Interception:** Before requiring `_app.asar`, `loader/index.js` wraps `electron.MessageChannelMain` and `win.webContents.postMessage` to capture AdvantageScope's `port2` (`windowPorts[window.id]`). This lets mods send native AdvantageScope commands (like `"open-files"`) straight into the active window.
4. **CSP-Safe UI & IPC:** `mod-preload.js` is registered via `session-created` to expose `ascope.invoke()` / `ascope.on()`. CSS is injected via `win.webContents.insertCSS()` (bypassing AdvantageScope's Content Security Policy), adding a bottom workspace switcher bar outside AdvantageScope's own DOM.
5. **Chained Boot:** The loader sets `app.getAppPath = () => originalAsar` and calls `require(originalAsar)`, booting AdvantageScope normally.

## Quick Start (macOS)

1. Patch a copy of AdvantageScope:
   ```bash
   chmod +x scripts/patch-macos.sh
   ./scripts/patch-macos.sh /Applications/AdvantageScope.app ~/Downloads/AdvantageScope-ModTest.app
   ```
2. Install the example mods into `~/.ascope-mods/`:
   ```bash
   mkdir -p ~/.ascope-mods
   cp -R mods/example-mod ~/.ascope-mods/
   cp -R mods/rio-log-manager ~/.ascope-mods/
   cd ~/.ascope-mods/rio-log-manager && npm install
   ```
3. Launch the patched app:
   ```bash
   ~/Downloads/AdvantageScope-ModTest.app/Contents/MacOS/AdvantageScope
   ```
   Loader logs are written to `/tmp/ascope-mod.log`.

## Mod Authoring Guide

Each mod lives in `~/.ascope-mods/<mod-id>/` with a `manifest.json`:

```json
{
  "id": "my-mod",
  "name": "My Mod",
  "version": "0.1.0",
  "main": "main.js",
  "renderer": "renderer.js",
  "styles": "styles.css"
}
```

### Backend API (`main.js`)
Export a function `module.exports = function (ctx) { ... }`. Available properties on `ctx`:

| Property | Description |
| :--- | :--- |
| `app`, `shell`, `dialog`, `BrowserWindow` | Electron main-process APIs |
| `asarPath` | Absolute path to `_app.asar` |
| `modDir` | Absolute path to this mod's directory |
| `log(msg)` | Writes a prefixed line to `/tmp/ascope-mod.log` |
| `handle(channel, fn)` | Registers an `ipcMain.handle("ascope-mod:" + channel, fn)` handler |
| `send(channel, ...args)` | Broadcasts an event to all open windows (`ascope-mod:` prefix added automatically) |
| `sendToApp(win, name, data)` | Posts `{ name, data }` directly to AdvantageScope's `hub.html` `MessagePort` |

#### Known AdvantageScope `MessagePort` Commands
- `sendToApp(win, "open-files", { files: ["/path/to/log.wpilog"], merge: false })` — Loads log(s) into the active window (`merge: true` merges with the currently open log).

### Renderer API (`renderer.js`)
Executed inside `hub.html` with `ascope` passed in as a parameter (and available on `window.ascope`):

- `ascope.registerView({ id, title, render(rootEl) })` — Adds a button to the bottom workspace switcher bar and mounts a full-window pane.
- `ascope.switchView(id)` — Switches active workspace (`"advantagescope"` returns to AdvantageScope).
- `ascope.invoke(channel, ...args)` — Calls a backend `handle(channel, ...)` handler and returns a Promise.
- `ascope.on(channel, callback)` — Listens for backend `send(channel, ...)` events; returns an unsubscribe function.

### Styling (`styles.css`)
Referenced via `"styles"` in `manifest.json`. Injected via `webContents.insertCSS()`, which bypasses AdvantageScope's CSP (do not inject `<style>` tags from JS).

## AdvantageScope `_app.asar` Architecture Notes

Key bundles inside `_app.asar/bundles/`:
- `main.js` — Electron main process (creates `MessageChannelMain`, sends `port1` to `hub.html`, stores `port2` in `windowPorts[win.id]`).
- `preload.js` — Native AdvantageScope preload script.
- `hub.js` — Main renderer UI (`www/hub.html`).
- `hub$wpilogWorker.js`, `hub$csvWorker.js`, `hub$dsLogWorker.js`, `hub$rlogWorker.js`, `hub$roadRunnerWorker.js` — Isolated log-decoder workers.

## Roadmap

- [ ] **Custom Log Decoders (MCAP):** Hook into AdvantageScope's file-open/worker dispatch pipeline to register `.mcap` decoders.
- [ ] **Driver Station Mod:** Full-window workspace for FRC DS telemetry and joystick I/O.
- [ ] **1-Click Rust Patcher:** Cross-platform standalone executable (macOS / Windows / Linux) to automate fuse flipping, `.asar` renaming, loader injection, and signing.
