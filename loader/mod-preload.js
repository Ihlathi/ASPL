const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("__asplBridge", {
  invoke: (channel, ...args) => ipcRenderer.invoke("aspl:" + channel, ...args),
  on: (channel, cb) => {
    const listener = (_event, ...args) => cb(...args);
    ipcRenderer.on("aspl:" + channel, listener);
    return () => ipcRenderer.removeListener("aspl:" + channel, listener);
  }
});
