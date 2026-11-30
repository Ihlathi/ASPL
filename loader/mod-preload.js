const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("__ascopeBridge", {
  invoke: (channel, ...args) => ipcRenderer.invoke("ascope-mod:" + channel, ...args),
  on: (channel, cb) => {
    const listener = (_event, ...args) => cb(...args);
    ipcRenderer.on("ascope-mod:" + channel, listener);
    return () => ipcRenderer.removeListener("ascope-mod:" + channel, listener);
  }
});
