const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const Module = require("node:module");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

function fixture(t) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "aspl-test-"));
  const app = new EventEmitter();
  const upstream = { boots: 0 };
  class MessageChannelMain {
    constructor() {
      this.port1 = {};
      this.port2 = { postMessage: (message) => { this.message = message; } };
    }
  }
  const electron = { app, MessageChannelMain };
  const load = Module._load;
  const entry = require.resolve("../loader");
  t.after(() => {
    Module._load = load;
    delete require.cache[entry];
    fs.rmSync(home, { recursive: true, force: true });
  });
  Module._load = function (request) {
    if (request === "electron") return electron;
    if (request === "os") return { homedir: () => home, tmpdir: () => home };
    if (request === path.resolve(__dirname, "../_app.asar")) {
      upstream.boots++;
      upstream.channel = new (require("electron").MessageChannelMain)();
      return;
    }
    return load.apply(this, arguments);
  };
  function install(manifest, files) {
    const pluginDir = path.join(home, ".aspl", "plugins", manifest.id);
    fs.mkdirSync(pluginDir, { recursive: true });
    fs.writeFileSync(path.join(pluginDir, "manifest.json"), JSON.stringify(manifest));
    for (const [name, content] of Object.entries(files)) {
      fs.writeFileSync(path.join(pluginDir, name), content);
    }
    return pluginDir;
  }
  function openWindow(url) {
    const window = {};
    const renderer = vm.createContext({ window }, { codeGeneration: { strings: false } });
    const css = [];
    const posted = [];
    const webContents = Object.assign(new EventEmitter(), {
      getURL: () => url,
      insertCSS: async (style) => { css.push(style); },
      executeJavaScript: async (script) => vm.runInContext(script, renderer),
      postMessage: (...args) => { posted.push(args); }
    });
    const win = Object.assign(new EventEmitter(), { id: 1, webContents });
    app.emit("browser-window-created", {}, win);
    return { win, window, css, posted };
  }
  return { home, app, upstream, MessageChannelMain, install, openWindow };
}

test("captures the upstream peer port and forwards the original transfer", (t) => {
  const { upstream, install, openWindow } = fixture(t);
  const pluginDir = install({ id: "port-test", version: "1", main: "main.js" }, {
    "main.js": "module.exports = ({ sendToApp }) => { module.exports.sendToApp = sendToApp; };"
  });
  require("../loader");
  const { win, posted } = openWindow("file:///upstream/hub.html");
  const { sendToApp } = require(path.join(pluginDir, "main.js"));
  assert.equal(sendToApp(win, "open-files", {}), false);
  const transfer = [upstream.channel.port1];
  win.webContents.postMessage("port", null, transfer);
  assert.deepEqual(posted, [["port", null, transfer]]);
  assert.equal(sendToApp(win, "open-files", { files: ["match.wpilog"] }), true);
  assert.deepEqual(upstream.channel.message, { name: "open-files", data: { files: ["match.wpilog"] } });
  win.emit("closed");
  assert.equal(sendToApp(win, "open-files", {}), false);
  assert.equal(upstream.boots, 1);
});

test("an empty plugin directory boots upstream without installing Electron hooks", (t) => {
  const { home, app, upstream, MessageChannelMain, openWindow } = fixture(t);
  const dataDir = path.join(home, ".aspl");
  const logPath = path.join(dataDir, "aspl.log");
  fs.mkdirSync(dataDir);
  fs.writeFileSync(logPath, "prior launch\n");

  require("../loader");

  assert.equal(upstream.boots, 1);
  assert.equal(app.getAppPath(), path.resolve(__dirname, "../_app.asar"));
  assert.equal(upstream.channel.constructor, MessageChannelMain);
  assert.ok(fs.statSync(path.join(dataDir, "plugins")).isDirectory());
  assert.doesNotMatch(fs.readFileSync(logPath, "utf8"), /prior launch/);
  assert.deepEqual(app.eventNames(), []);
  const { win, window, css } = openWindow("file:///upstream/hub.html");
  assert.equal(win.webContents.listenerCount("did-finish-load"), 0);
  assert.deepEqual(window, {});
  assert.deepEqual(css, []);
});

test("main and renderer plugins share APIs in dependency order across window targets", async (t) => {
  const { home, install, openWindow } = fixture(t);
  const consumer = install({
    id: "consumer", version: "1", dependencies: ["provider"],
    main: "main.js", renderer: "renderer.js", windows: ["extra.html"]
  }, {
    "main.js": "module.exports = (ctx) => { module.exports.result = ctx.use('provider').answer; module.exports.pluginDir = ctx.pluginDir; };",
    "renderer.js": "window.answer = aspl.use('provider').answer;"
  });
  install({
    id: "provider", version: "1", main: "main.js", renderer: "renderer.js",
    styles: ["one.css", "two.css"], windows: ["hub.html", "extra.html"]
  }, {
    "main.js": "module.exports = (ctx) => ctx.provide('provider', { answer: 42 });",
    "renderer.js": "aspl.provide('provider', { answer: 7 });",
    "one.css": "body { color: red; }",
    "two.css": "body { color: blue; }"
  });
  install({ id: "default-target", version: "1", styles: "default.css" }, {
    "default.css": "body { margin: 0; }"
  });
  install({ id: "broken", version: "1", dependencies: ["missing"] }, {});
  require("../loader");

  const consumerMain = require(path.join(consumer, "main.js"));
  assert.equal(consumerMain.result, 42);
  assert.equal(consumerMain.pluginDir, consumer);
  const log = fs.readFileSync(path.join(home, ".aspl", "aspl.log"), "utf8");
  assert.match(log, /broken/);
  assert.match(log, /missing/);

  const extra = openWindow("file:///upstream/extra.html?view=1#section");
  const hub = openWindow("file:///upstream/hub.html");
  const other = openWindow("file:///upstream/unmatched.html");
  for (const { win } of [extra, hub, other]) {
    for (const onLoad of win.webContents.listeners("did-finish-load")) await onLoad();
  }

  assert.equal(extra.window.answer, 7);
  assert.equal(extra.window.aspl.version, "0.1.0");
  assert.deepEqual(extra.css, ["body { color: red; }", "body { color: blue; }"]);
  extra.window.aspl.provide("extra-only", true);
  assert.equal(hub.window.aspl.use("extra-only"), undefined);
  assert.equal(hub.window.answer, undefined);
  assert.deepEqual(hub.css, [...extra.css, "body { margin: 0; }"]);
  assert.deepEqual(other.window, {});
  assert.deepEqual(other.css, []);
});

test("renderer failures are logged per plugin and later plugins still inject", async (t) => {
  const { home, install, openWindow } = fixture(t);
  install({ id: "a-missing-style", version: "1", styles: "missing.css" }, {});
  install({ id: "b-throws", version: "1", renderer: "renderer.js" }, {
    "renderer.js": 'throw new Error("renderer failed");'
  });
  install({ id: "c-healthy", version: "1", renderer: "renderer.js" }, {
    "renderer.js": "window.healthy = true;"
  });
  require("../loader");

  const { win, window } = openWindow("file:///upstream/hub.html");
  for (const onLoad of win.webContents.listeners("did-finish-load")) await onLoad();

  const log = fs.readFileSync(path.join(home, ".aspl", "aspl.log"), "utf8");
  assert.match(log, /\[a-missing-style\].*missing\.css/);
  assert.match(log, /\[b-throws\][\s\S]*Error: renderer failed/);
  assert.equal(window.healthy, true);
});

test("blank and invalid window URLs are ignored silently", async (t) => {
  const { home, install, openWindow } = fixture(t);
  install({ id: "plugin", version: "1", styles: "style.css", windows: ["blank"] }, {
    "style.css": "body { color: red; }"
  });
  require("../loader");

  const logPath = path.join(home, ".aspl", "aspl.log");
  const before = fs.readFileSync(logPath, "utf8");
  for (const url of ["", " ", "not a URL", "about:blank"]) {
    const { win, window, css } = openWindow(url);
    for (const onLoad of win.webContents.listeners("did-finish-load")) await onLoad();
    assert.deepEqual(window, {});
    assert.deepEqual(css, []);
  }
  assert.equal(fs.readFileSync(logPath, "utf8"), before);
});
