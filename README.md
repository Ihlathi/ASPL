<div align="center">
  <img src="assets/icon.png" width="112" alt="ASPL icon">
  <h1>AdvantageScope Plugin Loader</h1>
  <p>Native patcher and plugin runtime for AdvantageScope.</p>
</div>

## About

ASPL runs plugins inside an existing [AdvantageScope](https://github.com/Mechanical-Advantage/AdvantageScope) installation. The loader adds no interface of its own. Plugins can run code in the main process and renderer, inject styles, and communicate over Electron IPC.

The native patcher applies ASPL in one click when it finds a single AdvantageScope installation. It runs on macOS, Windows, and Linux.

## Installation

Download the asset for your platform from [GitHub Releases](https://github.com/Ihlathi/ASPL/releases).

| Platform | Release asset |
| --- | --- |
| macOS (Apple Silicon and Intel) | `aspl-patcher-macos-universal.zip` |
| Windows x64 | `aspl-patcher-windows-x64.exe` |
| Linux x64 | `aspl-patcher-linux-x64.tar.gz` |
| Linux ARM64 | `aspl-patcher-linux-arm64.tar.gz` |

- **macOS.** Unzip the download and open **ASPL Patcher.app**. If macOS blocks the first launch, open **System Settings**, select **Privacy & Security**, and click **Open Anyway**. Confirm when prompted.
- **Windows.** Close AdvantageScope, then open the downloaded executable.
- **Linux.** Run the patcher in a desktop session. The release targets Ubuntu 24.04 and needs Zenity for message dialogs, a desktop portal backend for the file picker, and OpenGL for the installation selector. Extract the archive for your architecture and run the executable. For Linux x64, use these commands in the download directory.

  ```bash
  tar -xzf aspl-patcher-linux-x64.tar.gz
  ./aspl-patcher
  ```

If the patcher finds several installs, choose the ones to patch and click **Patch Selected**. If it finds none, select the AdvantageScope `.app` bundle on macOS or the installation directory on Windows or Linux. If AdvantageScope was open during patching on macOS or Linux, restart it.

At launch, the loader creates `~/.aspl/plugins/` and resets `~/.aspl/aspl.log`. ASPL resolves `~` with Node's `os.homedir()` on each platform. Give each plugin its own directory with a `manifest.json` and the files it declares.

```text
~/.aspl/
├── aspl.log
└── plugins/
    └── my-plugin/
        ├── manifest.json
        ├── main.js
        ├── renderer.js
        ├── base.css
        └── theme.css
```

## Building from Source

Install Node.js 22 or later and stable Rust 1.92 or later.

- **Windows.** Use the MSVC Rust toolchain with the Visual Studio C++ Build Tools and Windows SDK. The build uses the SDK resource compiler to embed `assets/icon.ico`.
- **Ubuntu.** Install `libwayland-dev`, `libxkbcommon-dev`, and `libgl1-mesa-dev` to build the patcher. For runtime dependencies, see [Installation](#installation).

Run the tests and build the executable from the repository root.

```bash
node --test
(cd patcher && cargo test --locked)
(cd patcher && cargo build --release --locked --bin aspl-patcher)
```

Run `patcher/target/release/aspl-patcher` on macOS or Linux. On Windows, run `patcher/target/release/aspl-patcher.exe`.

### Patch a local copy on macOS

The development script copies AdvantageScope and patches the copy. It replaces anything at the destination path, so choose a dedicated path.

1. Create the patched copy.

	```bash
	./scripts/patch-macos.sh /Applications/AdvantageScope.app ~/Downloads/AdvantageScope-ModTest.app
	```

2. Launch the patched copy.

	```bash
	~/Downloads/AdvantageScope-ModTest.app/Contents/MacOS/AdvantageScope
	```

## How It Works

1. **Electron fuses.** The patcher turns off ASAR integrity validation and ASAR-only loading in each Electron V1 fuse wire so Electron can use the loader's unpacked entry point.
2. **ASAR shim.** The patcher renames the original `app.asar` and its unpacked directory, if present, to `_app.asar` and `_app.asar.unpacked`. It installs the embedded loader as `app/` in the resources directory. If only `_app.asar` exists, the patcher reuses it. The loader sets `app.getAppPath()` to the original archive and starts AdvantageScope.
3. **Plugin resolution.** The loader reads manifests and visits plugin IDs and dependency IDs in lexicographic order. Dependencies load before their consumers. The loader logs invalid manifests, duplicate IDs, missing dependencies, and cycles. It skips invalid plugins and their transitive dependents. Plugins can share APIs within the main process or within the same renderer page.
4. **MessagePort interception.** AdvantageScope's `main.js` creates a message channel, transfers `port1` to `hub.html`, and retains `port2` in `windowPorts[win.id]`. ASPL captures `port2` for `sendToApp` when AdvantageScope transfers `port1`. The original archive still supplies `preload.js`, the `hub.js` renderer for `www/hub.html`, and the log decoder workers (`hub$wpilogWorker.js`, `hub$csvWorker.js`, `hub$dsLogWorker.js`, `hub$rlogWorker.js`, and `hub$roadRunnerWorker.js`).

<details>
<summary>Rust patcher library</summary>

Add `patcher/` as a Cargo path dependency named `aspl-patcher`. Call `aspl_patcher::patch(install_path)` with a local AdvantageScope installation. The library resolves paths inside the supplied installation.

`discover_installations()` scans standard application and WPILib directories. `discover_in_roots(&roots)` checks custom locations. Both return validated installs sorted by canonical path with aliases removed. `validate_install(path)` checks a specific directory or bundle. Its `already_patched` field is true when `_app.asar` exists and `app.asar` is absent.

Call `check_running_policy()` before patching. It returns `ProcessStatus::BlockPatching` when AdvantageScope is running on Windows, `ProcessStatus::WarnRestart` when it is running on macOS or Linux, and `ProcessStatus::NotRunning` when it is closed. Use `is_advantagescope_running()` for a boolean result. Both checks return an I/O error if process enumeration fails. The caller decides whether to call `patch`.

| Install | Electron binary | Resources |
| --- | --- | --- |
| macOS `.app` | `Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework` | `Contents/Resources` |
| Windows directory | `AdvantageScope.exe` or `AdvantageScope (WPILib).exe` | `resources` |
| Linux directory | `advantagescope`, `advantagescope-wpilib`, `electron`, or a unique top-level executable with the Electron fuse sentinel | `resources` |

On macOS, the patcher stages and ad-hoc signs a copy of the app, then exchanges it with the original bundle. The parent directory needs room for the copy and permission to exchange the bundles. `patch_with_signer` accepts a custom `Signer` for the staged copy.

When a patch fails, match on the boxed `PatchFailure` with `error.cause.as_ref()`. `PatchError::rollback` reports whether the patcher restored the install. Incomplete recovery reports failed operations and the workspace with any remaining backups. A committed patch can return a cleanup warning with the path that still needs removal. Use one patcher or updater at a time. After an interruption, inspect the retained `.aspl-transaction` workspace before retrying.

</details>

## Plugin Authoring

Save `manifest.json` in the plugin directory. The following example declares a plugin that depends on a separate plugin with the ID `provider-plugin`.

```json
{
	"id": "my-plugin",
	"version": "0.1.0",
	"name": "My Plugin",
	"dependencies": ["provider-plugin"],
	"main": "main.js",
	"renderer": "renderer.js",
	"styles": ["base.css", "theme.css"],
	"windows": ["hub.html"]
}
```

Only `id` and `version` are required. Use a unique ID, nonblank strings, and paths relative to the plugin directory. The optional `name` appears in discovery logs. `dependencies` lists required plugin IDs. `styles` accepts a CSS path or an array of CSS paths and preserves their order. `windows` lists the page filenames for renderer scripts and styles and defaults to `["hub.html"]`.

### Main API

Export a synchronous CommonJS function with `module.exports = (ctx) => { ... }`.

| Context member | Behavior |
| --- | --- |
| `app`, `shell`, `dialog`, `BrowserWindow` | Electron main-process APIs. |
| `asarPath`, `pluginDir` | Absolute paths to `_app.asar` and the plugin directory. |
| `log(message)` | Append a line tagged with the plugin ID to `~/.aspl/aspl.log`. |
| `handle(channel, handler)` | Register an IPC handler that receives the Electron event followed by the arguments. |
| `send(channel, ...args)` | Broadcast an IPC event to open windows. |
| `sendToApp(win, name, data)` | Post `{ name, data }` to the window's AdvantageScope MessagePort. Return `false` if no port is available. |
| `provide(key, api)`, `use(key)` | Share API values with other main entry points. |

For example, `ctx.sendToApp(win, "open-files", { files: ["/path/to/log.wpilog"], merge: false })` opens a log in the specified window.

### Renderer API

ASPL exposes `window.aspl` on pages with matching renderer scripts or styles. Renderer scripts also receive it as the `aspl` parameter. ASPL skips blank or invalid page URLs. If a stylesheet or script fails, the loader logs the plugin ID and continues with the next plugin on that page.

| API member | Behavior |
| --- | --- |
| `version` | ASPL loader version. |
| `invoke(channel, ...args)` | Call a main-process `handle` handler and return a promise. |
| `on(channel, callback)` | Listen for messages from `send` and return an unsubscribe function. |
| `provide(key, api)`, `use(key)` | Share API values with scripts on the current page. |

Use the same channel name on each side. The preload bridge at `window.__asplBridge` handles the `aspl:` IPC prefix.

### Sharing APIs

A provider calls `provide("provider-plugin:api", api)` during initialization. A consumer declares `provider-plugin` as a dependency and calls `use("provider-plugin:api")`. The main process and each renderer page have separate registries, so renderer plugins must target the same page to share APIs. `provide` returns `false` and warns for invalid or duplicate keys and for `undefined` values. `use` returns `undefined` for an unavailable key.

See the definitions for `AsplManifest`, `AsplMainContext`, `AsplRendererApi`, and `Window.aspl` in the [TypeScript declarations](types/aspl.d.ts).

## Repository Structure

```text
.github/workflows/  CI and release packaging
assets/             Application icon artwork
loader/             Electron entry point, preload, and plugin resolution
patcher/            Rust patching library and native executable
scripts/            macOS development patch script
test/               Loader tests
types/              TypeScript declarations for plugins
```

List the tracked files in these directories with `git ls-files .github/workflows assets loader patcher scripts test types`.

## Roadmap

- [x] Main-process plugins, renderer scripts, styles, and shared plugin APIs.
- [x] Rust patching library for macOS, Windows, and Linux.
- [x] AdvantageScope install discovery and running-process detection.
- [x] Native patcher and release packaging for all three platforms.
- [x] ASPL application icons for macOS and Windows releases.
- [ ] Custom log decoders for formats such as MCAP.
- [ ] Driver Station plugin for FRC telemetry and joystick I/O.
