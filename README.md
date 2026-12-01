# AdvantageScope Plugin Loader

ASPL runs plugins inside an existing [AdvantageScope](https://github.com/Mechanical-Advantage/AdvantageScope) installation. ASPL adds no interface of its own. Plugins can supply main-process code, renderer code, and styles.

## Download & Run

Open the [GitHub Releases page](https://github.com/Ihlathi/ASPL/releases) and download the patcher for your platform from **Assets**.

| Platform | Asset |
| :--- | :--- |
| macOS (Apple Silicon and Intel) | `aspl-patcher-macos-universal.zip` |
| Windows x64 | `aspl-patcher-windows-x64.exe` |
| Linux x64 | `aspl-patcher-linux-x64.tar.gz` |
| Linux ARM64 | `aspl-patcher-linux-arm64.tar.gz` |

On macOS, unzip the download and open **ASPL Patcher.app**. If macOS blocks the first launch, go to **System Settings** → **Privacy & Security** and click **Open Anyway**. Confirm when prompted.

On Windows, open the downloaded executable.

On Linux, extract the archive for your architecture and run `./aspl-patcher` from the extraction directory. For Linux x64, run these commands in the download directory.

```bash
tar -xzf aspl-patcher-linux-x64.tar.gz
./aspl-patcher
```

The Linux build targets Ubuntu 24.04. Run it in a desktop session with Zenity installed for message dialogs.

## Patch a copy on macOS

1. Create a patched copy at a new destination. The script replaces anything at the destination path.

	```bash
	./scripts/patch-macos.sh /Applications/AdvantageScope.app ~/Downloads/AdvantageScope-ModTest.app
	```

2. Launch the patched copy.

	```bash
	~/Downloads/AdvantageScope-ModTest.app/Contents/MacOS/AdvantageScope
	```

ASPL creates `~/.aspl/plugins/` and resets `~/.aspl/aspl.log` at launch. The home path comes from `os.homedir()` on each platform.

## Plugin manifest

Place each plugin in `~/.aspl/plugins/<plugin-id>/` with a `manifest.json` in the plugin directory.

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

| Field | Value |
| :--- | :--- |
| `id` | Required unique plugin ID. |
| `version` | Required version string. |
| `name` | Optional display name for discovery logs. |
| `dependencies` | Optional array of required plugin IDs. |
| `main` | Optional path to a CommonJS main entry point. |
| `renderer` | Optional path to a renderer script. |
| `styles` | Optional CSS path or array of CSS paths. ASPL inserts styles in array order. |
| `windows` | Optional array of page filenames. Defaults to `["hub.html"]` and applies to renderer scripts and styles. |

Use nonblank strings and paths relative to the plugin directory. ASPL visits plugin IDs and each plugin's dependency IDs in lexicographic order. It loads the dependencies before the dependent plugin. It logs invalid manifests, duplicate IDs, missing dependencies, and cycles in `~/.aspl/aspl.log`. It skips invalid plugins and their transitive dependents.

## Main API

Export a synchronous initialization function with `module.exports = (ctx) => { ... }` in the main entry point.

| Context property | Behavior |
| :--- | :--- |
| `app`, `shell`, `dialog`, `BrowserWindow` | Electron main-process APIs. |
| `asarPath` | Absolute path to the original AdvantageScope archive, `_app.asar`. |
| `pluginDir` | Absolute path to the plugin directory. |
| `log(message)` | Append a line with the plugin ID to `~/.aspl/aspl.log`. |
| `handle(channel, handler)` | Register an Electron IPC handler. The handler receives the event followed by the arguments. |
| `send(channel, ...args)` | Broadcast an IPC event to all open windows. |
| `sendToApp(win, name, data)` | Post `{ name, data }` to the window's AdvantageScope MessagePort. Returns `false` when no port is available. |
| `provide(key, api)`, `use(key)` | Share and read API values among main entry points. |

For example, `ctx.sendToApp(win, "open-files", { files: ["/path/to/log.wpilog"], merge: false })` opens a log in the specified window.

## Renderer API

ASPL exposes `window.aspl` on each page with a matching renderer script or stylesheet. Renderer scripts also receive the API as the `aspl` parameter.

ASPL ignores blank or invalid page URLs. If a plugin stylesheet or renderer script fails, ASPL logs the error with the plugin ID and continues with the next plugin on that page.

| Member | Behavior |
| :--- | :--- |
| `version` | ASPL loader version. |
| `invoke(channel, ...args)` | Call a main-process `handle` handler and return a promise. |
| `on(channel, callback)` | Listen for messages from `send` and return an unsubscribe function. |
| `provide(key, api)`, `use(key)` | Share and read API values among renderer scripts on the current page. |

ASPL adds the `aspl:` IPC prefix. Pass the same channel name to each side without the prefix. The preload implementation exposes the bridge as `window.__asplBridge`.

## Sharing plugin APIs

A provider calls `provide("provider-plugin:api", api)` during initialization. A consumer lists `"provider-plugin"` in its manifest dependencies, then calls `use("provider-plugin:api")` to read the value. For renderer API sharing, both plugins must target the same page.

Each page and the main process have separate registries. Keys must be nonblank strings. `provide` returns `false` and warns if the key is invalid, already registered, or paired with `undefined`. `use` returns `undefined` for an unavailable key.

Use [the TypeScript declarations](types/aspl.d.ts) for `AsplManifest`, `AsplMainContext`, `AsplRendererApi`, and the `Window.aspl` global.

## Run the standalone patcher

Install Rust 1.92 or later. On Linux, install Zenity and a desktop portal
backend that provides the file picker. The selector requires OpenGL.

Build the executable from the repository root.

```bash
(cd patcher && cargo build --release --locked --bin aspl-patcher)
```

Run `patcher/target/release/aspl-patcher` on macOS or Linux. On Windows, run
`patcher/target/release/aspl-patcher.exe`.

Close AdvantageScope before patching on Windows. On macOS and Linux, restart
AdvantageScope after patching if it was open.

The patcher applies ASPL immediately when it finds one installation. If it finds
several, choose the installations and select **Patch Selected**. If it finds
none, select the AdvantageScope `.app` bundle on macOS or the installation
directory on Windows or Linux when prompted.

## Rust patcher library

Add `patcher/` as a Cargo path dependency named `aspl-patcher`. Call
`aspl_patcher::patch(install_path)` with an existing AdvantageScope install.
The library resolves paths inside the supplied install.

`discover_installations()` scans standard application and WPILib directories on
macOS, Windows, and Linux. `discover_in_roots(&roots)` checks custom locations. Both
return validated installs sorted by canonical path, with aliases removed.
`validate_install(path)` checks a selected directory or bundle directly. Its
`already_patched` field is true when `_app.asar` exists and `app.asar` is absent.

Call `check_running_policy()` before patching. It returns
`ProcessStatus::BlockPatching` when AdvantageScope is running on Windows,
`ProcessStatus::WarnRestart` when it is running on macOS or Linux, and
`ProcessStatus::NotRunning` when it is closed. Use `is_advantagescope_running()`
for a boolean process check. Both functions return an I/O error if process
enumeration fails. These checks leave the decision to call `patch` to you.

| Install | Electron binary | Resources |
| :--- | :--- | :--- |
| macOS `.app` | `Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework` | `Contents/Resources` |
| Windows directory | `AdvantageScope.exe` or `AdvantageScope (WPILib).exe` | `resources` |
| Linux directory | `advantagescope`, `advantagescope-wpilib`, `electron`, or a unique top-level executable with the Electron fuse sentinel | `resources` |

The library disables the ASAR integrity and ASAR-only loading fuses in every
Electron V1 wire. When `app.asar` exists, it replaces `_app.asar` and any
underscored unpacked files with the current archive and its unpacked directory.
When only `_app.asar` exists, the library reuses it. Each run writes the embedded
loader into the resources directory as `app/`.

On macOS, the patcher stages and ad-hoc signs a copy of the app, then exchanges it
with the original bundle. The parent directory needs space for the copy and
permission to exchange the bundles. `patch_with_signer` accepts a custom
`Signer` for the staged bundle.

When a patch fails, use `error.cause.as_ref()` to match on the boxed
`PatchFailure`. The `PatchError::rollback` field reports whether the patcher
restored the installation. If recovery is incomplete, the error lists the failed
operations and the workspace that contains any remaining backups. A committed
patch can return a cleanup warning with the path that still needs removal.
Use one patcher or updater at a time. If the process is interrupted, inspect
the retained `.aspl-transaction` workspace before retrying.

## Run the tests

```bash
node --test
(cd patcher && cargo test)
```

## AdvantageScope archive

The patch script moves AdvantageScope's `app.asar` and `app.asar.unpacked` to `_app.asar` and `_app.asar.unpacked`. It installs `loader/` as Electron's `app/` entry point. ASPL sets `app.getAppPath()` to `_app.asar` and starts AdvantageScope.

| Original bundle | Role |
| :--- | :--- |
| `main.js` | Creates the message channel, transfers `port1` to `hub.html`, and retains `port2` in `windowPorts[win.id]`. |
| `preload.js` | AdvantageScope's preload script. |
| `hub.js` | Renderer code for `www/hub.html`. |
| `hub$wpilogWorker.js`, `hub$csvWorker.js`, `hub$dsLogWorker.js`, `hub$rlogWorker.js`, `hub$roadRunnerWorker.js` | Log decoder workers. |

ASPL captures `port2` for `sendToApp` when AdvantageScope transfers `port1`.

## Roadmap

- [ ] Custom log decoders for formats such as MCAP.
- [ ] Driver Station plugin for FRC telemetry and joystick I/O.
- [x] Rust patching library for macOS, Windows, and Linux.
- [x] AdvantageScope install discovery and running-process detection.
- [x] Standalone patcher interface.
