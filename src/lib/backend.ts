// Picks the backend the UI talks to: the real Tauri commands (api.ts), or — only when the page
// runs in a plain browser (`npm run dev`) — an in-memory mock. The mock is loaded with a dynamic
// import so it is a separate chunk that the Tauri build never executes.
import { api as tauriApi, events as tauriEvents } from "./api";

export type Api = typeof tauriApi;
export type Events = typeof tauriEvents;

export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// Live ES-module bindings: importers see the reassigned value after initBackend().
export let api: Api = tauriApi;
export let events: Events = tauriEvents;
export let mockMode = false;
/** Mock only: puts the UI into the state named by `?mockView=` once the store is ready. */
export let mockScenario: (() => Promise<void>) | null = null;

let initialised: Promise<void> | null = null;

export function initBackend(): Promise<void> {
  if (!initialised) {
    initialised = (async () => {
      if (isTauri()) return;
      const mock = await import("./mock");
      const m = mock.createMockBackend();
      api = m.api;
      events = m.events;
      mockScenario = mock.runScenario;
      mockMode = true;
    })();
  }
  return initialised;
}
