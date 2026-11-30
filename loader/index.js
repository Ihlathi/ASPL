const fs = require("fs");
const os = require("os");
const path = require("path");
const Module = require("module");
const electron = require("electron");
const { app, ipcMain, shell, dialog, BrowserWindow } = electron;

const MODS_DIR = path.join(os.homedir(), ".ascope-mods");
const LOG_FILE = path.join(os.tmpdir(), "ascope-mod.log");
const originalAsar = path.join(__dirname, "..", "_app.asar");
const log = (msg) => {
  try {
    fs.appendFileSync(LOG_FILE, `[${new Date().toISOString()}] ${msg}\n`);
  } catch {}
};

fs.mkdirSync(MODS_DIR, { recursive: true });
log("--- Booting AScope Modloader ---");

// Intercept AdvantageScope's MessageChannelMain ports so mods can talk directly to hub.html.
// AdvantageScope transfers port1 to the renderer and stores port2 in windowPorts[win.id].
const portPairs = new WeakMap();
const ascopePorts = new Map(); // window.id -> main-side MessagePortMain

const OrigMessageChannelMain = electron.MessageChannelMain;
function WrappedMessageChannelMain() {
  const ch = new OrigMessageChannelMain();
  portPairs.set(ch.port1, ch.port2);
  portPairs.set(ch.port2, ch.port1);
  return ch;
}

const electronProxy = new Proxy(electron, {
  get(target, prop) {
    if (prop === "MessageChannelMain") return WrappedMessageChannelMain;
    return Reflect.get(target, prop, target);
  }
});

const origLoad = Module._load;
Module._load = function (request, parent, isMain) {
  if (request === "electron") return electronProxy;
  return origLoad.apply(this, arguments);
};

function sendToAdvantageScope(win, name, data) {
  const port = win && ascopePorts.get(win.id);
  if (!port) return false;
  port.postMessage({ name, data });
  return true;
}

// Register our preload bridge on every session before windows load
const preloadPath = path.join(__dirname, "mod-preload.js");
app.on("session-created", (ses) => {
  try {
    if (typeof ses.registerPreloadScript === "function") {
      ses.registerPreloadScript({ type: "frame", filePath: preloadPath });
    } else {
      ses.setPreloads([...ses.getPreloads(), preloadPath]);
    }
  } catch (err) {
    log("Preload registration error: " + (err.stack || err));
  }
});

function loadModManifests() {
  const mods = [];
  for (const entry of fs.readdirSync(MODS_DIR, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const modDir = path.join(MODS_DIR, entry.name);
    const manifestPath = path.join(modDir, "manifest.json");
    if (!fs.existsSync(manifestPath)) continue;
    try {
      const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
      mods.push({ ...manifest, dir: modDir });
      log(`Discovered mod: ${manifest.name || entry.name} (${manifest.version || "0.0.0"})`);
    } catch (err) {
      log(`Failed to parse ${manifestPath}: ${err.message}`);
    }
  }
  return mods;
}

const mods = loadModManifests();

function sendToAllWindows(channel, ...args) {
  for (const win of BrowserWindow.getAllWindows()) {
    if (!win.isDestroyed()) {
      win.webContents.send("ascope-mod:" + channel, ...args);
    }
  }
}

// 1. Load backend (main process) scripts
for (const mod of mods) {
  if (!mod.main) continue;
  try {
    const modMain = require(path.join(mod.dir, mod.main));
    if (typeof modMain === "function") {
      modMain({
        app,
        shell,
        dialog,
        BrowserWindow,
        asarPath: originalAsar,
        modDir: mod.dir,
        log: (m) => log(`[${mod.id}] ${m}`),
        handle: (channel, fn) => ipcMain.handle("ascope-mod:" + channel, fn),
        send: sendToAllWindows,
        sendToApp: sendToAdvantageScope
      });
    }
    log(`Loaded main for: ${mod.id}`);
  } catch (err) {
    log(`Error in main for ${mod.id}: ${err.stack || err}`);
  }
}

// 2. Switcher bar CSS (injected via insertCSS to bypass CSP)
const SWITCHER_CSS = `
  #ascope-switcher-bar {
    position: fixed !important; bottom: 0 !important; left: 0 !important; right: 0 !important;
    height: 32px !important; background: #141416 !important; border-top: 1px solid #2e2e32 !important;
    display: flex !important; align-items: center !important; gap: 4px !important; padding: 0 8px !important;
    z-index: 2147483647 !important; font-family: system-ui, -apple-system, sans-serif !important;
    user-select: none !important; box-sizing: border-box !important; -webkit-app-region: no-drag !important;
  }
  .ascope-switcher-btn {
    height: 24px !important; padding: 0 10px !important; border-radius: 5px !important; border: none !important;
    background: transparent !important; color: #a1a1aa !important; font-size: 12px !important;
    font-weight: 600 !important; cursor: pointer !important; display: inline-flex !important;
    align-items: center !important; gap: 6px !important; -webkit-app-region: no-drag !important;
  }
  .ascope-switcher-btn:hover { background: rgba(255, 255, 255, 0.08) !important; color: #ffffff !important; }
  .ascope-switcher-btn.active { background: #27272a !important; color: #4ade80 !important; }
  .ascope-view-pane {
    position: fixed !important; top: 0 !important; left: 0 !important; right: 0 !important; bottom: 32px !important;
    z-index: 2147483640 !important; background: #1c1c1e !important; color: #f4f4f5 !important;
    display: flex !important; flex-direction: column !important; font-family: system-ui, -apple-system, sans-serif !important;
  }
  .ascope-view-pane[hidden] { display: none !important; }
  .ascope-view-header {
    height: 38px !important; flex-shrink: 0 !important; display: flex !important; align-items: center !important;
    padding-left: 82px !important; padding-right: 16px !important; background: #141416 !important;
    border-bottom: 1px solid #2e2e32 !important; font-size: 13px !important; font-weight: 600 !important;
    -webkit-app-region: drag !important; user-select: none !important;
  }
  .ascope-view-body {
    flex: 1 !important; overflow: hidden !important; display: flex !important;
    box-sizing: border-box !important; -webkit-app-region: no-drag !important;
  }
`;

// 3. Renderer runtime injected into hub.html
const RENDERER_RUNTIME = `
(() => {
  if (window.ascope) return;

  const bar = document.createElement("div");
  bar.id = "ascope-switcher-bar";
  document.body.appendChild(bar);

  const views = new Map();

  function setActive(id) {
    for (const [viewId, entry] of views.entries()) {
      const isMatch = viewId === id;
      entry.button.classList.toggle("active", isMatch);
      if (entry.pane) entry.pane.hidden = !isMatch;
    }
  }

  const scopeBtn = document.createElement("button");
  scopeBtn.className = "ascope-switcher-btn active";
  scopeBtn.textContent = "📊 AdvantageScope";
  scopeBtn.onclick = () => setActive("advantagescope");
  bar.appendChild(scopeBtn);
  views.set("advantagescope", { button: scopeBtn, pane: null });

  window.ascope = {
    version: "0.2.0",
    switchView: setActive,
    invoke: (channel, ...args) => {
      if (!window.__ascopeBridge) return Promise.reject(new Error("Mod IPC bridge not ready"));
      return window.__ascopeBridge.invoke(channel, ...args);
    },
    on: (channel, cb) => {
      if (!window.__ascopeBridge) return () => {};
      return window.__ascopeBridge.on(channel, cb);
    },
    registerView({ id, title, render }) {
      const button = document.createElement("button");
      button.className = "ascope-switcher-btn";
      button.textContent = title;
      button.onclick = () => setActive(id);
      bar.appendChild(button);

      const pane = document.createElement("div");
      pane.className = "ascope-view-pane";
      pane.hidden = true;

      const header = document.createElement("div");
      header.className = "ascope-view-header";
      header.textContent = title;

      const body = document.createElement("div");
      body.className = "ascope-view-body";

      pane.appendChild(header);
      pane.appendChild(body);
      document.body.appendChild(pane);

      views.set(id, { button, pane });

      try {
        render(body);
      } catch (err) {
        body.innerHTML = "<pre style='padding:20px;color:#f87171'>" + err.stack + "</pre>";
      }
    }
  };
})();
`;

// 4. Hook each window to capture its MessagePort and inject mod UIs
app.on("browser-window-created", (_event, win) => {
  const origPostMessage = win.webContents.postMessage.bind(win.webContents);
  win.webContents.postMessage = (channel, message, transfer) => {
    if (Array.isArray(transfer)) {
      for (const item of transfer) {
        if (portPairs.has(item)) {
          ascopePorts.set(win.id, portPairs.get(item));
          log(`Captured AdvantageScope MessagePort for window ${win.id}`);
        }
      }
    }
    return origPostMessage(channel, message, transfer);
  };
  win.on("closed", () => ascopePorts.delete(win.id));

  win.webContents.on("did-finish-load", async () => {
    const url = win.webContents.getURL();
    if (!url.endsWith("hub.html")) return;

    try {
      await win.webContents.insertCSS(SWITCHER_CSS);
      await win.webContents.executeJavaScript(RENDERER_RUNTIME);
      for (const mod of mods) {
        if (mod.styles) {
          const css = fs.readFileSync(path.join(mod.dir, mod.styles), "utf8");
          await win.webContents.insertCSS(css);
        }
        if (mod.renderer) {
          const code = fs.readFileSync(path.join(mod.dir, mod.renderer), "utf8");
          await win.webContents.executeJavaScript(
            `new Function("ascope", ${JSON.stringify(code)})(window.ascope);`
          );
          log(`Injected renderer for: ${mod.id}`);
        }
      }
    } catch (err) {
      log(`Renderer injection error: ${err.stack || err}`);
    }
  });
});

// 5. Boot the real AdvantageScope
app.getAppPath = () => originalAsar;
require(originalAsar);
