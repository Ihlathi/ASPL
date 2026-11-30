const fs = require("fs");
const os = require("os");
const path = require("path");
const Module = require("module");
const electron = require("electron");
const { app, ipcMain, shell, dialog, BrowserWindow } = electron;
const { readPluginManifests } = require("./discovery");
const { createRegistry } = require("./registry");
const { resolvePlugins } = require("./resolver");
const { version } = require("./package.json");

const dataDir = path.join(os.homedir(), ".aspl");
const pluginsDir = path.join(dataDir, "plugins");
const logFile = path.join(dataDir, "aspl.log");
const originalAsar = path.join(__dirname, "..", "_app.asar");

function log(message) {
  try {
    fs.appendFileSync(logFile, `[${new Date().toISOString()}] ${message}\n`);
  } catch {}
}

function installRendererRuntime(version, registry) {
  if (window.aspl) return;
  window.aspl = {
    version,
    invoke: (channel, ...args) => {
      if (!window.__asplBridge) return Promise.reject(new Error("ASPL IPC bridge not ready"));
      return window.__asplBridge.invoke(channel, ...args);
    },
    on: (channel, callback) => {
      if (!window.__asplBridge) return () => {};
      return window.__asplBridge.on(channel, callback);
    },
    ...registry
  };
}

function bootPlugins(plugins) {
  const portPairs = new WeakMap();
  const appPorts = new Map();
  const OriginalMessageChannelMain = electron.MessageChannelMain;

  function WrappedMessageChannelMain() {
    const channel = new OriginalMessageChannelMain();
    portPairs.set(channel.port1, channel.port2);
    portPairs.set(channel.port2, channel.port1);
    return channel;
  }

  const electronProxy = new Proxy(electron, {
    get(target, prop) {
      if (prop === "MessageChannelMain") return WrappedMessageChannelMain;
      return Reflect.get(target, prop, target);
    }
  });

  const originalLoad = Module._load;
  Module._load = function (request) {
    if (request === "electron") return electronProxy;
    return originalLoad.apply(this, arguments);
  };

  const preloadPath = path.join(__dirname, "mod-preload.js");
  app.on("session-created", (session) => {
    try {
      if (typeof session.registerPreloadScript === "function") {
        session.registerPreloadScript({ type: "frame", filePath: preloadPath });
      } else {
        session.setPreloads([...session.getPreloads(), preloadPath]);
      }
    } catch (err) {
      log(`Preload registration error: ${err.stack || err}`);
    }
  });

  const rendererRuntime = `(${installRendererRuntime})(${JSON.stringify(version)}, (${createRegistry})());`;
  app.on("browser-window-created", (_event, win) => {
    const contents = win.webContents;
    const originalPostMessage = contents.postMessage.bind(contents);
    contents.postMessage = (channel, message, transfer) => {
      if (Array.isArray(transfer)) {
        for (const item of transfer) {
          if (portPairs.has(item)) {
            appPorts.set(win.id, portPairs.get(item));
            log(`Captured AdvantageScope MessagePort for window ${win.id}`);
          }
        }
      }
      return originalPostMessage(channel, message, transfer);
    };
    win.on("closed", () => appPorts.delete(win.id));

    contents.on("did-finish-load", async () => {
      try {
        const url = contents.getURL();
        if (url === "about:blank" || !URL.canParse(url)) return;
        const page = path.posix.basename(new URL(url).pathname);
        const matchingPlugins = plugins.filter((plugin) =>
          plugin.windows.includes(page) && (plugin.renderer || plugin.styles.length)
        );
        if (matchingPlugins.length === 0) return;

        await contents.executeJavaScript(rendererRuntime);
        for (const plugin of matchingPlugins) {
          try {
            for (const style of plugin.styles) {
              await contents.insertCSS(fs.readFileSync(path.join(plugin.dir, style), "utf8"));
            }
            if (plugin.renderer) {
              const code = fs.readFileSync(path.join(plugin.dir, plugin.renderer), "utf8");
              await contents.executeJavaScript(`(function (aspl) {\n${code}\n})(window.aspl);`);
              log(`Injected renderer for: ${plugin.id}`);
            }
          } catch (err) {
            log(`[${plugin.id}] Renderer injection error: ${err.stack || err}`);
          }
        }
      } catch (err) {
        log(`Renderer injection error: ${err.stack || err}`);
      }
    });
  });

  function sendToAllWindows(channel, ...args) {
    for (const win of BrowserWindow.getAllWindows()) {
      if (!win.isDestroyed()) win.webContents.send("aspl:" + channel, ...args);
    }
  }

  function sendToAdvantageScope(win, name, data) {
    const port = win && appPorts.get(win.id);
    if (!port) return false;
    port.postMessage({ name, data });
    return true;
  }

  const registry = createRegistry(log);
  for (const plugin of plugins) {
    log(`Discovered plugin: ${plugin.name || plugin.id} (${plugin.version})`);
    if (!plugin.main) continue;
    try {
      const initialize = require(path.join(plugin.dir, plugin.main));
      if (typeof initialize !== "function") {
        throw new TypeError("Plugin main must export a function");
      }
      initialize({
        app,
        shell,
        dialog,
        BrowserWindow,
        asarPath: originalAsar,
        pluginDir: plugin.dir,
        log: (message) => log(`[${plugin.id}] ${message}`),
        handle: (channel, handler) => ipcMain.handle("aspl:" + channel, handler),
        send: sendToAllWindows,
        sendToApp: sendToAdvantageScope,
        ...registry
      });
      log(`Loaded main for: ${plugin.id}`);
    } catch (err) {
      log(`Error in main for ${plugin.id}: ${err.stack || err}`);
    }
  }
}

try {
  fs.mkdirSync(dataDir, { recursive: true });
  fs.writeFileSync(logFile, "");
} catch {}
log("--- Booting ASPL ---");

const { plugins, errors } = resolvePlugins(readPluginManifests(pluginsDir, log));
for (const error of errors) log(error);
if (plugins.length > 0) bootPlugins(plugins);

app.getAppPath = () => originalAsar;
require(originalAsar);
