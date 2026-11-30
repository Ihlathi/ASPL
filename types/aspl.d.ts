import type { App, BrowserWindow, Dialog, IpcMainInvokeEvent, Shell } from "electron";

export interface AsplManifest {
  id: string;
  version: string;
  name?: string;
  /** Plugin IDs that must load before this plugin. */
  dependencies?: string[];
  /** CommonJS main entry point, relative to the plugin directory. */
  main?: string;
  /** JavaScript renderer entry point, relative to the plugin directory. */
  renderer?: string;
  /** CSS paths relative to the plugin directory, in injection order. */
  styles?: string | string[];
  /** Page filenames for renderer scripts and styles. Defaults to ["hub.html"]. */
  windows?: string[];
}

interface AsplApiRegistry {
  /** Register a defined API value under a nonblank key. Returns false if rejected. */
  provide(key: string, api: unknown): boolean;
  /** Get an API from this registry, or undefined when the key is absent. */
  use<Api = unknown>(key: string): Api | undefined;
}

export interface AsplMainContext extends AsplApiRegistry {
  app: App;
  shell: Shell;
  dialog: Dialog;
  BrowserWindow: typeof BrowserWindow;
  asarPath: string;
  pluginDir: string;
  log(message: string): void;
  handle<Args extends unknown[], Result>(
    channel: string,
    handler: (event: IpcMainInvokeEvent, ...args: Args) => Result
  ): void;
  send(channel: string, ...args: unknown[]): void;
  /** Post a native AdvantageScope message. Returns false if the window has no captured port. */
  sendToApp(win: BrowserWindow | null, name: string, data?: unknown): boolean;
}

export interface AsplRendererApi extends AsplApiRegistry {
  version: string;
  invoke<Result = unknown>(channel: string, ...args: unknown[]): Promise<Result>;
  /** Listen for plugin IPC messages. Returns an unsubscribe function. */
  on<Args extends unknown[]>(channel: string, callback: (...args: Args) => void): () => void;
}

declare global {
  interface Window {
    /** Available in pages that load ASPL renderer scripts or styles. */
    aspl?: AsplRendererApi;
  }
}
