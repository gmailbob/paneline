// Application state: hosts, open connections (several at once, one shown), per-pane mode
// (composer vs raw) and the glue between backend events, the terminal registry and the UI.
import { untrack } from "svelte";
import type {
  ConnStatus,
  ConnTarget,
  HostEntry,
  LayoutEvent,
  OpenState,
  PaneInfo,
  Settings,
  StateEvent,
  TmuxAction,
  WindowInfo,
} from "$lib/api";
import { api, events, initBackend, mockScenario } from "$lib/backend";
import { terminals } from "$lib/terminals";
import { DEFAULT_THEME_ID, presetById, type TerminalPreset } from "$lib/themes";
import { AlertScanner, type Alert } from "$lib/alerts";
import {
  DEFAULT_FONT_ID,
  FONT_SIZE_DEFAULT,
  FONT_SIZE_MAX,
  FONT_SIZE_MIN,
  fontById,
  fontSize,
  type TerminalFont,
} from "$lib/fonts";

/** Unsent input for one pane. */
export interface Draft {
  text: string;
  /** Position while browsing history (null = editing the draft). */
  histIdx: number | null;
  /** The draft as it was when history browsing started. */
  histDraft: string;
}
const NO_DRAFT: Readonly<Draft> = { text: "", histIdx: null, histDraft: "" };

export interface Conn {
  /** Local id, stable for the lifetime of the entry (survives user-triggered reconnects). */
  uid: number;
  /** HostEntry.id this connection was opened from. */
  hostId: string;
  /** Backend connection id; null while `connect` is in flight. */
  id: string | null;
  label: string;
  target: ConnTarget;
  session: string;
  status: ConnStatus;
  message: string | null;
  sessionName: string;
  windows: WindowInfo[];
  /** Lines sent from the input line, to any of its panes. */
  history: string[];
  /** Unsent input by pane id, so text typed for one window can't be sent to another. */
  drafts: Record<string, Draft>;
  /** The pane last shown, whose draft stays up while there is no layout (reconnecting). */
  lastPane: string;
  /**
   * Set from ⌘T until the new window is there: lines already entered for it. What is typed
   * meanwhile belongs to the new window, not to the one still on screen.
   */
  opening: string[] | null;
  /** Reopened at launch and not attached since: don't create the session if it has ended. */
  attachOnly: boolean;
}

export type View =
  | { kind: "none" }
  | { kind: "host"; hostId: string }
  | { kind: "conn"; uid: number };

const noSettings = (): Settings => ({
  hiddenHosts: [],
  mutedHosts: [],
  workingHosts: [],
  terminalTheme: null,
  terminalFont: null,
  terminalFontSize: null,
  dark: false,
  sidebarHidden: false,
});

declare global {
  interface Window {
    /** The saved settings, put there by the backend before the page loads (lib.rs). */
    __PANELINE_SETTINGS__?: Settings;
  }
}
/** Settings known from the start, so the first frame is already right; not in the mock. */
const initialSettings = (): Settings | undefined =>
  typeof window === "undefined" ? undefined : window.__PANELINE_SETTINGS__;

/** Light or dark page (the variables in app.css). */
function paintTheme(dark: boolean): void {
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

export const SESSION_RE = /^[A-Za-z0-9_.-]+$/;
/** Session name used when the user doesn't pick one (same default as the backend). */
export const DEFAULT_SESSION = "paneline";
const HISTORY_MAX = 200;
const RESIZE_DEBOUNCE_MS = 100;
/** A copy on the server this soon after the user did something in the pane is theirs. */
const COPY_WINDOW_MS = 10_000;
/** Draft key for a window that is still being opened. */
const NEW_WINDOW = "new";
/** A new window that hasn't shown up after this long isn't coming. */
const OPENING_LIMIT_MS = 10_000;

export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

export const paneKey = (connId: string, paneId: string) =>
  `${connId}/${paneId}`;

export function sameTarget(a: ConnTarget, b: ConnTarget): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** The connection is attached or trying to be (not ended). */
export const isLive = (c: Conn) =>
  c.status !== "disconnected" && c.status !== "error";

export function activeWindow(c: Conn): WindowInfo | undefined {
  return c.windows.find((w) => w.active) ?? c.windows[0];
}
export function activePane(c: Conn): PaneInfo | undefined {
  const w = activeWindow(c);
  return w?.panes.find((p) => p.active) ?? w?.panes[0];
}

type SendItem =
  | { kind: "raw"; paneId: string; data: string }
  | {
      kind: "job";
      run: () => Promise<void>;
      resolve: () => void;
      reject: (e: unknown) => void;
    };

class AppStore {
  hosts = $state<HostEntry[]>([]);
  hostsError = $state<string | null>(null);
  hostsLoaded = $state(false);
  settings = $state<Settings>(initialSettings() ?? noSettings());
  settingsLoaded = $state(initialSettings() !== undefined);
  /** Sidebar "Hidden" group expanded (remembered for the session only). */
  hiddenOpen = $state(false);
  conns = $state<Conn[]>([]);
  view = $state<View>({ kind: "none" });
  /** Transient notice for failed actions, shown in the main area. */
  notice = $state<string | null>(null);
  /** Short confirmation of something that happened by itself. */
  toast = $state<string | null>(null);
  /** The find bar is open, with this text. */
  finding = $state(false);
  findText = $state("");
  /** paneKey -> pane is on the alternate screen. */
  alt = $state<Record<string, boolean>>({});
  /**
   * `${conn uid}:${window id}` -> what happened in a window that isn't in view: "output" (new
   * output) or "bell" (a bell / OSC 9 / OSC 777 notification). Cleared when the window is viewed.
   */
  attention = $state<Record<string, "output" | "bell">>({});
  /** The Paneline window is visible and focused. */
  appActive = $state(true);
  /** paneKey -> manual raw-mode choice; cleared on the next screen switch. */
  rawOverride = $state<Record<string, boolean>>({});

  /** The pane whose draft is open in the popup editor. It stays on that pane until closed. */
  editor = $state<{ uid: number; paneId: string } | null>(null);

  /** Registered by the Composer / TerminalView components. */
  focusComposer: () => void = () => {};
  focusTerminal: () => void = () => {};

  private nextUid = 1;
  private started = false;
  private noticeTimer: ReturnType<typeof setTimeout> | undefined;
  private toastTimer: ReturnType<typeof setTimeout> | undefined;
  private saveTimer: ReturnType<typeof setTimeout> | undefined;
  private toSave: OpenState | null = null;
  /** What was open last time has been opened again; from then on changes are saved. */
  private reopened = $state(false);
  private lastCopy = { text: "", at: 0 };
  /** Where and when the user last did something in a terminal. */
  private lastInput = { pane: "", at: 0 };
  private pendingState = new Map<string, StateEvent>();
  private pendingLayout = new Map<string, LayoutEvent>();
  private inFlight = 0;
  private lastSize = new Map<
    string,
    { cols: number; rows: number; sent: boolean }
  >();
  private resizeTimers = new Map<string, ReturnType<typeof setTimeout>>();
  /** Settings as last confirmed by the backend, and the fields with a write in flight. */
  private saved: Settings = initialSettings() ?? noSettings();
  private saving = new Set<keyof Settings>();
  /** Connections whose next layout is the first after (re)connecting. */
  private reattached = new Set<number>();
  /**
   * The window picked last, until tmux has confirmed it (or the connection is back). Layouts
   * requested before the pick still name the previous window; they don't undo it.
   */
  private picked = new Map<number, { windowId: string }>();
  /** Panes that existed when a new window was asked for. */
  private knownPanes = new Map<number, Set<string>>();
  /** tmux actions per connection, one at a time: Tauri may run two calls in either order. */
  private actions = new Map<string, Promise<void>>();
  private scanners = new Map<string, AlertScanner>();
  private lastNotified = new Map<string, number>();

  get shown(): Conn | undefined {
    const v = this.view;
    return v.kind === "conn"
      ? this.conns.find((c) => c.uid === v.uid)
      : undefined;
  }

  /** Colour preset of the terminal area (unknown ids fall back to the default). */
  get termPreset(): TerminalPreset {
    return presetById(this.settings.terminalTheme);
  }

  /** Terminal font (unknown ids fall back to the system monospace). */
  get termFont(): TerminalFont {
    return fontById(this.settings.terminalFont);
  }

  /** Terminal font size in points. */
  get termFontSize(): number {
    return fontSize(this.settings.terminalFontSize);
  }

  /** Attention state of one window (see `attention`). */
  windowAttention(c: Conn, windowId: string): "output" | "bell" | undefined {
    return this.attention[`${c.uid}:${windowId}`];
  }

  /** Strongest attention state among a connection's windows. */
  connAttention(c: Conn): "output" | "bell" | undefined {
    let best: "output" | "bell" | undefined;
    for (const w of c.windows) {
      const a = this.attention[`${c.uid}:${w.id}`];
      if (a === "bell") return a;
      if (a) best = a;
    }
    return best;
  }

  /** Strongest attention state among the connections that aren't shown (for the closed panel). */
  get elsewhereAttention(): "output" | "bell" | undefined {
    const states = this.conns
      .filter((c) => c !== this.shown)
      .map((c) => this.connAttention(c));
    return states.find((a) => a === "bell") ?? states.find((a) => a);
  }

  /** Output from a pane: mark its window if it isn't in view; notify on a background bell. */
  private onPaneOutput(
    connId: string,
    paneId: string,
    bytes: Uint8Array,
  ): void {
    const pk = paneKey(connId, paneId);
    let sc = this.scanners.get(pk);
    if (!sc) this.scanners.set(pk, (sc = new AlertScanner()));
    const alerts = sc.feed(bytes);
    const c = this.conns.find((x) => x.id === connId);
    const w = c?.windows.find((x) => x.panes.some((p) => p.id === paneId));
    if (!c || !w) return;
    const onScreen =
      this.view.kind === "conn" && this.view.uid === c.uid && w.active;
    const k = `${c.uid}:${w.id}`;
    if (alerts.length > 0) {
      const inFront = onScreen && this.appActive;
      if (inFront && activePane(c)?.id === paneId) return;
      if (!inFront && this.attention[k] !== "bell") this.attention[k] = "bell";
      if (!this.isMuted(c.hostId))
        this.notifyAlert(c, w.name, pk, alerts[alerts.length - 1]);
    } else if (!onScreen && !this.attention[k]) {
      this.attention[k] = "output";
    }
  }

  /** One notification per pane per few seconds (a burst of bells is one event). */
  private notifyAlert(c: Conn, windowName: string, pk: string, a: Alert): void {
    const now = Date.now();
    if (now - (this.lastNotified.get(pk) ?? 0) < 4000) return;
    this.lastNotified.set(pk, now);
    const where = `${c.label} · ${windowName}`;
    const title = a.title ? `${a.title} — ${where}` : where;
    const body = a.body ?? (a.title ? "" : "Needs your attention (bell)");
    api.notify(title, body).catch(() => {});
  }

  get selectedHost(): HostEntry | undefined {
    const v = this.view;
    return v.kind === "host"
      ? this.hosts.find((h) => h.id === v.hostId)
      : undefined;
  }

  byId(connId: string): Conn | undefined {
    return this.conns.find((c) => c.id === connId);
  }

  isRaw(connId: string, paneId: string): boolean {
    if (this.byId(connId)?.opening) return false;
    const k = paneKey(connId, paneId);
    return this.rawOverride[k] ?? this.alt[k] ?? false;
  }

  /** Raw mode of the shown connection's active pane. */
  get raw(): boolean {
    const c = this.shown;
    const p = c && activePane(c);
    return !!(c?.id && p && this.isRaw(c.id, p.id));
  }

  toggleRaw(): void {
    const c = this.shown;
    const p = c && activePane(c);
    if (!c?.id || !p || c.opening) return;
    const k = paneKey(c.id, p.id);
    const next = !this.isRaw(c.id, p.id);
    this.rawOverride[k] = next;
    if (next) this.focusTerminal();
    else this.focusComposer();
  }

  /** False while the user is in another text field (renaming a tab, say) or a dialog. */
  mayTakeFocus(): boolean {
    const el = document.activeElement;
    return !(
      document.querySelector("dialog[open]") ||
      (el?.matches("input, textarea, select") &&
        !el.closest(".composer, .xterm"))
    );
  }

  /** Put the focus where typing goes: the terminal in raw mode, else the input line. */
  takeFocus(): void {
    if (!this.mayTakeFocus()) return;
    if (this.raw) this.focusTerminal();
    else this.focusComposer();
  }

  flash(msg: string): void {
    this.notice = msg;
    clearTimeout(this.noticeTimer);
    this.noticeTimer = setTimeout(() => (this.notice = null), 6000);
  }

  /**
   * Text copied on the server goes to the Mac clipboard: tmux buffers and OSC 52. Only while
   * its window is in front, so nothing changes the clipboard behind the user's back.
   */
  private async copied(text: string): Promise<void> {
    if (!text) return;
    // One copy often arrives both ways.
    const now = Date.now();
    if (text === this.lastCopy.text && now - this.lastCopy.at < 2000) return;
    this.lastCopy = { text, at: now };
    try {
      await api.writeClipboard(text);
      this.toast = "Copied to the Mac clipboard";
      clearTimeout(this.toastTimer);
      this.toastTimer = setTimeout(() => (this.toast = null), 1800);
    } catch (e) {
      this.flash(`Couldn’t copy to the Mac clipboard: ${errText(e)}`);
    }
  }

  /**
   * tmux says that something was copied, but not where: it may have been a script in another
   * session. So it counts only if this connection's pane is in view and was just used.
   */
  private copyIsOurs(connId: string): boolean {
    const c = this.shown;
    const p = c && activePane(c);
    return (
      this.appActive &&
      c?.id === connId &&
      !!p &&
      this.lastInput.pane === paneKey(connId, p.id) &&
      Date.now() - this.lastInput.at < COPY_WINDOW_MS
    );
  }

  private noteInput(connId: string, paneId: string): void {
    this.lastInput = { pane: paneKey(connId, paneId), at: Date.now() };
  }

  /** What to open again next time: everything but sessions that ended with nothing unsent. */
  private openState(): OpenState {
    const conns = this.conns.filter(
      (c) =>
        c.status !== "disconnected" ||
        Object.values(c.drafts).some((d) => d.text),
    );
    const shown = conns.findIndex((c) => c.uid === this.shown?.uid);
    return {
      conns: conns.map((c) => ({
        hostId: c.hostId,
        label: c.label,
        target: c.target,
        session: c.session,
        drafts: Object.fromEntries(
          Object.entries(c.drafts)
            .filter(([id]) => id !== NEW_WINDOW)
            .map(([id, d]) => [id, d.text]),
        ),
        lastPane: c.lastPane,
      })),
      shown: shown < 0 ? null : shown,
    };
  }

  private saveOpen(): void {
    clearTimeout(this.saveTimer);
    this.saveTimer = undefined;
    if (this.toSave) api.saveOpen(this.toSave).catch(() => {});
    this.toSave = null;
  }

  /** Open what was open last time, attaching only to sessions that are still there. */
  private async reopen(): Promise<void> {
    try {
      const { conns, shown } = await api.loadOpen();
      const uids = conns.map((o) => {
        const c = this.addConn(o.hostId, o.label, o.target, o.session);
        for (const [id, text] of Object.entries(o.drafts))
          c.drafts[id] = { ...NO_DRAFT, text };
        c.lastPane = o.lastPane;
        c.attachOnly = true;
        return c.uid;
      });
      const uid = shown === null ? undefined : uids[shown];
      if (uid !== undefined) this.view = { kind: "conn", uid };
      for (const u of uids) void this.startConnect(u);
    } catch {
      // Only a convenience: start with nothing open.
    } finally {
      this.reopened = true;
    }
  }

  async init(): Promise<void> {
    if (this.started) return;
    this.started = true;
    await initBackend();
    // The terminals follow the selected preset, including optimistic changes from the picker.
    $effect.root(() => {
      $effect(() =>
        terminals.setTheme(this.termPreset.theme, this.termPreset.isDark),
      );
      // So does the rest of the window, as far as light or dark goes.
      $effect(() => {
        if (!this.settingsLoaded) return;
        const dark = this.termPreset.isDark;
        paintTheme(dark);
        api.setAppearance(dark).catch(() => {});
      });
      // Viewing a window clears its mark (once the app is in front).
      $effect(() => {
        const v = this.view;
        if (v.kind !== "conn" || !this.appActive) return;
        const c = this.conns.find((x) => x.uid === v.uid);
        const w = c && activeWindow(c);
        if (!c || !w) return;
        const k = `${c.uid}:${w.id}`;
        if (untrack(() => this.attention[k])) delete this.attention[k];
      });
      // Dock badge: windows that asked for attention (muted hosts don't count).
      $effect(() => {
        const live = new Set(
          this.conns
            .filter((c) => !this.isMuted(c.hostId))
            .flatMap((c) => c.windows.map((w) => `${c.uid}:${w.id}`)),
        );
        const n = Object.entries(this.attention).filter(
          ([k, v]) => v === "bell" && live.has(k),
        ).length;
        api.setAttentionCount(n).catch(() => {});
      });
      // Menu-bar menu: "N connected".
      $effect(() => {
        const total = this.conns.length;
        const up = this.conns.filter((c) => c.status === "connected").length;
        api.setTrayStatus(up, total).catch(() => {});
      });
      $effect(() => {
        const open = $state.snapshot(this.openState()) as OpenState;
        if (!this.reopened) return;
        // Also in the middle of steady typing, so that quitting loses next to nothing.
        this.toSave = open;
        this.saveTimer ??= setTimeout(() => this.saveOpen(), 300);
      });
      $effect(() => terminals.setFont(this.termFont.css, this.termFontSize));
      $effect(() =>
        document.documentElement.style.setProperty(
          "--term-mono",
          this.termFont.css,
        ),
      );
    });
    terminals.hooks = {
      isRaw: (connId, paneId) => this.isRaw(connId, paneId),
      onAltChange: (connId, paneId, alternate) => {
        const k = paneKey(connId, paneId);
        this.alt[k] = alternate;
        delete this.rawOverride[k];
        // Not in the middle of typing: the rest of the line would go to the program as keys.
        const on = this.byId(connId);
        if (alternate && on && this.draft(on, paneId))
          this.rawOverride[k] = false;
        const c = this.shown;
        if (c?.id === connId && activePane(c)?.id === paneId) this.takeFocus();
      },
      redirectToComposer: () => this.focusComposer(),
      onData: (connId, paneId, data) => {
        // Nothing typed while the connection is down is kept: the banner says it is down.
        if (this.byId(connId)?.status === "connected")
          this.queueRaw(connId, paneId, data);
      },
      onPaste: (connId, paneId, text) => {
        if (this.byId(connId)?.status !== "connected") return;
        this.noteInput(connId, paneId);
        this.queueJob(connId, () =>
          api.sendInput(connId, paneId, text, true, false),
        ).catch((e) => this.flash(errText(e)));
      },
      onOutput: (connId, paneId, bytes) =>
        this.onPaneOutput(connId, paneId, bytes),
      onStale: (connId, paneId) => {
        // While not connected there is nothing to ask: re-attaching redraws every pane.
        if (this.byId(connId)?.status === "connected")
          api.requestRestore(connId, paneId).catch(() => {});
      },
      onCopy: (connId, paneId, text) => {
        const c = this.shown;
        if (this.appActive && c?.id === connId && activePane(c)?.id === paneId)
          void this.copied(text);
      },
      onLink: (url) => {
        api.openUrl(url).catch((e) => this.flash(errText(e)));
      },
      onWheel: (connId, paneId, data) => {
        if (this.byId(connId)?.status === "connected")
          this.queueRaw(connId, paneId, data);
      },
    };
    const syncActive = () => {
      const was = this.appActive;
      this.appActive =
        document.visibilityState === "visible" && document.hasFocus();
      // ~/.ssh/config may have been edited meanwhile.
      if (this.appActive && !was && this.hostsLoaded) void this.refreshHosts();
    };
    syncActive();
    window.addEventListener("focus", syncActive);
    window.addEventListener("blur", syncActive);
    document.addEventListener("visibilitychange", syncActive);
    await Promise.all([
      events.onOutput((e) => terminals.output(e.connId, e.paneId, e.dataB64)),
      events.onRestore((e) => terminals.restore(e)),
      events.onState((e) => this.onState(e)),
      events.onLayout((e) => this.onLayout(e)),
      events.onBuffer((e) => {
        if (!this.copyIsOurs(e.connId)) return;
        api
          .readBuffer(e.connId, e.name)
          .then((text) => {
            if (this.copyIsOurs(e.connId)) void this.copied(text);
          })
          .catch(() => {}); // replaced or deleted again already
      }),
    ]);
    await Promise.all([this.refreshHosts(), this.loadSettings()]);
    await this.reopen();
    if (mockScenario) await mockScenario();
  }

  async refreshHosts(): Promise<void> {
    try {
      const { hosts, error } = await api.listHosts();
      // Only a real change: the host page starts over when its host is replaced.
      if (JSON.stringify(hosts) !== JSON.stringify(this.hosts))
        this.hosts = hosts;
      this.hostsError = error;
    } catch (e) {
      this.hostsError = errText(e);
    } finally {
      this.hostsLoaded = true;
    }
  }

  async loadSettings(): Promise<void> {
    try {
      const s = await api.getSettings();
      this.saved = s;
      this.adopt(s);
    } catch (e) {
      this.flash(`Couldn’t read Paneline’s settings: ${errText(e)}`);
    } finally {
      this.settingsLoaded = true;
    }
  }

  /** Take settings returned by the backend, keeping choices that are still being saved. */
  private adopt(s: Settings): void {
    const next = { ...s };
    for (const k of this.saving)
      (next as unknown as Record<string, unknown>)[k] = this.settings[k];
    this.settings = next;
  }

  /**
   * Persist the current values of `keys` with `write` (which reads them when called). The UI has
   * already applied them. Changing them again while a write is in flight sends one more write
   * with the latest values afterwards, so what is saved is always the last choice. On failure
   * the fields go back to the last saved values.
   */
  private async persist(
    keys: (keyof Settings)[],
    write: () => Promise<Settings>,
    what: string,
  ): Promise<void> {
    if (keys.some((k) => this.saving.has(k))) return;
    const snap = () => JSON.stringify(keys.map((k) => this.settings[k]));
    for (const k of keys) this.saving.add(k);
    try {
      for (;;) {
        const sending = snap();
        let s: Settings;
        try {
          s = await write();
        } catch (e) {
          for (const k of keys)
            (this.settings as unknown as Record<string, unknown>)[k] =
              this.saved[k];
          this.flash(`Couldn’t save ${what}: ${errText(e)}`);
          return;
        }
        this.saved = s;
        if (snap() === sending) {
          for (const k of keys) this.saving.delete(k);
          this.adopt(s);
          return;
        }
      }
    } finally {
      for (const k of keys) this.saving.delete(k);
    }
  }

  /** Switch the terminal colour preset: applied at once (live), then saved. Default = `null`. */
  async setTerminalTheme(id: string): Promise<void> {
    this.settings.terminalTheme =
      presetById(id).id === DEFAULT_THEME_ID ? null : id;
    await this.persist(
      ["terminalTheme"],
      () => api.setTerminalTheme(this.settings.terminalTheme),
      "the terminal colours",
    );
  }

  /** Switch the terminal font and/or size (live), then save. Defaults are stored as `null`. */
  async setTerminalFont(change: {
    font?: string;
    size?: number;
  }): Promise<void> {
    if (change.font !== undefined)
      this.settings.terminalFont =
        fontById(change.font).id === DEFAULT_FONT_ID ? null : change.font;
    if (change.size !== undefined) {
      const n = fontSize(change.size);
      this.settings.terminalFontSize = n === FONT_SIZE_DEFAULT ? null : n;
    }
    await this.persist(
      ["terminalFont", "terminalFontSize"],
      () =>
        api.setTerminalFont(
          this.settings.terminalFont,
          this.settings.terminalFontSize,
        ),
      "the terminal font",
    );
  }

  /** Close or reopen the left panel (⌘B), remembered across launches. */
  async toggleSidebar(): Promise<void> {
    this.settings.sidebarHidden = !this.settings.sidebarHidden;
    await this.persist(
      ["sidebarHidden"],
      () => api.setSidebarHidden(this.settings.sidebarHidden),
      "the panel’s state",
    );
  }

  /** ⌘+ / ⌘− / ⌘0. */
  bumpFontSize(delta: 1 | -1 | 0): void {
    const now = this.termFontSize;
    const next =
      delta === 0
        ? FONT_SIZE_DEFAULT
        : Math.min(FONT_SIZE_MAX, Math.max(FONT_SIZE_MIN, now + delta));
    if (next !== now) void this.setTerminalFont({ size: next });
  }

  isHidden(id: string): boolean {
    return this.settings.hiddenHosts.includes(id);
  }

  isWorking(id: string): boolean {
    return this.settings.workingHosts.includes(id);
  }

  /** Hide / unhide a host in the sidebar's host list (optimistic, persisted by the backend). */
  async setHidden(id: string, hidden: boolean): Promise<void> {
    if (this.isHidden(id) === hidden) return;
    const before = this.settings.hiddenHosts;
    this.settings.hiddenHosts = hidden
      ? [...before, id]
      : before.filter((x) => x !== id);
    try {
      this.adopt(await api.setHostHidden(id, hidden));
    } catch (e) {
      this.settings.hiddenHosts = before;
      this.flash(
        `Couldn’t ${hidden ? "hide" : "unhide"} the host: ${errText(e)}`,
      );
    }
  }

  isMuted(id: string): boolean {
    return this.settings.mutedHosts.includes(id);
  }

  /** Per-host notification mute (no macOS notifications, no Dock badge; tab dots stay). */
  async setMuted(id: string, muted: boolean): Promise<void> {
    if (this.isMuted(id) === muted) return;
    const before = this.settings.mutedHosts;
    this.settings.mutedHosts = muted
      ? [...before, id]
      : before.filter((x) => x !== id);
    try {
      this.adopt(await api.setHostMuted(id, muted));
    } catch (e) {
      this.settings.mutedHosts = before;
      this.flash(
        `Couldn’t ${muted ? "mute" : "unmute"} the host: ${errText(e)}`,
      );
    }
  }

  /** Remember that ssh worked for this host (it then gets automatic session listings). Once per host. */
  markWorking(id: string): void {
    if (this.isWorking(id)) return;
    this.settings.workingHosts = [...this.settings.workingHosts, id];
    api
      .markHostWorking(id)
      .then((s) => this.adopt(s))
      .catch(() => {
        // Not worth a notice: the host just won't auto-list sessions next time.
      });
  }

  async deleteHost(id: string): Promise<void> {
    try {
      await api.deleteConnection(id);
      if (this.view.kind === "host" && this.view.hostId === id)
        this.view = { kind: "none" };
      await this.refreshHosts();
    } catch (e) {
      this.flash(errText(e));
    }
  }

  private addConn(
    hostId: string,
    label: string,
    target: ConnTarget,
    session: string,
  ): Conn {
    this.conns.push({
      uid: this.nextUid++,
      hostId,
      id: null,
      label,
      target,
      session,
      status: "connecting",
      message: null,
      sessionName: session,
      windows: [],
      history: [],
      drafts: {},
      lastPane: "",
      opening: null,
      attachOnly: false,
    });
    return this.conns[this.conns.length - 1];
  }

  async connect(host: HostEntry, session: string): Promise<void> {
    const c = this.addConn(host.id, host.name, host.target, session);
    this.view = { kind: "conn", uid: c.uid };
    await this.startConnect(c.uid);
  }

  /** The entry for `session` on `target`, preferring a live one. */
  connFor(target: ConnTarget, session: string): Conn | undefined {
    const matches = this.conns.filter(
      (c) =>
        sameTarget(c.target, target) &&
        (c.sessionName === session || c.session === session),
    );
    return matches.find(isLive) ?? matches[0];
  }

  /** Show the connection to `session` on `host` if there is one (reconnecting it if it ended), else connect. */
  async open(host: HostEntry, session: string): Promise<void> {
    const c = this.connFor(host.target, session);
    if (!c) return this.connect(host, session);
    this.view = { kind: "conn", uid: c.uid };
    if (!isLive(c)) await this.reconnect(c.uid);
  }

  /** Reconnect an entry that ended (error / disconnected) as a fresh backend connection. */
  async reconnect(uid: number, startNew = false): Promise<void> {
    const c = this.conns.find((x) => x.uid === uid);
    if (!c) return;
    if (startNew) c.attachOnly = false;
    this.picked.delete(uid); // a window of the connection that ended
    if (c.id) {
      terminals.disposeConn(c.id);
      this.forgetPanes(c.id);
    }
    c.id = null;
    c.windows = [];
    c.status = "connecting";
    c.message = null;
    await this.startConnect(uid);
  }

  private async startConnect(uid: number): Promise<void> {
    const entry = () => this.conns.find((x) => x.uid === uid);
    const c = entry();
    if (!c) return;
    this.reattached.add(uid);
    this.inFlight++;
    try {
      const id = await api.connect(c.target, c.session, !c.attachOnly);
      const now = entry();
      if (!now) {
        // Closed while connecting.
        api.disconnect(id).catch(() => {});
        terminals.disposeConn(id);
        return;
      }
      now.id = id;
      const st = this.pendingState.get(id);
      const lay = this.pendingLayout.get(id);
      this.pendingState.delete(id);
      this.pendingLayout.delete(id);
      if (st) this.onState(st);
      if (lay) this.onLayout(lay);
    } catch (e) {
      const now = entry();
      if (now) {
        now.status = "error";
        now.message = errText(e);
      }
    } finally {
      this.inFlight--;
      if (this.inFlight === 0) {
        this.pendingState.clear();
        this.pendingLayout.clear();
      }
    }
  }

  /** Disconnect (if live) and remove the entry. */
  async close(uid: number): Promise<void> {
    const idx = this.conns.findIndex((x) => x.uid === uid);
    if (idx < 0) return;
    const c = this.conns[idx];
    const id = c.id;
    const live = isLive(c);
    this.conns.splice(idx, 1);
    if (this.view.kind === "conn" && this.view.uid === uid) {
      const next = this.conns[Math.min(idx, this.conns.length - 1)];
      this.view = next ? { kind: "conn", uid: next.uid } : { kind: "none" };
    }
    if (id) {
      terminals.disposeConn(id);
      this.lastSize.delete(id);
      this.actions.delete(id);
      this.forgetPanes(id);
      if (live) {
        try {
          await api.disconnect(id);
        } catch (e) {
          this.flash(errText(e));
        }
      }
    }
  }

  /** Drop what is remembered about panes of a connection, except those in `live`. */
  private forgetPanes(connId: string, live?: Set<string>): void {
    const gone = (key: string) =>
      key.startsWith(connId + "/") && !live?.has(key.slice(connId.length + 1));
    for (const rec of [this.alt, this.rawOverride])
      for (const k of Object.keys(rec)) if (gone(k)) delete rec[k];
    for (const map of [this.scanners, this.lastNotified])
      for (const k of map.keys()) if (gone(k)) map.delete(k);
  }

  private onState(e: StateEvent): void {
    const c = this.byId(e.connId);
    if (!c) {
      if (this.inFlight > 0) this.pendingState.set(e.connId, e);
      return;
    }
    const was = c.status;
    c.status = e.status;
    if (e.status !== "connected") {
      this.reattached.add(c.uid);
      this.opened(c, null);
    }
    c.message = e.message;
    if (e.status === "connected" && was !== "connected") {
      c.attachOnly = false;
      this.markWorking(c.hostId);
      // Re-send the last known size (once after connect / re-attach).
      const s = this.lastSize.get(e.connId);
      if (s) this.sendResize(e.connId, s.cols, s.rows);
      // A tab picked while the connection was down.
      const pick = this.picked.get(c.uid);
      if (pick)
        void this.tmux(c, { type: "selectWindow", windowId: pick.windowId });
    }
  }

  private onLayout(e: LayoutEvent): void {
    const c = this.byId(e.connId);
    if (!c) {
      if (this.inFlight > 0) this.pendingLayout.set(e.connId, e);
      return;
    }
    // Renamed on the server: reconnecting goes to the session's current name.
    c.sessionName = c.session = e.sessionName;
    const typedFor = activePane(c)?.id ?? c.lastPane;
    c.windows = [...e.windows].sort((a, b) => a.index - b.index);
    const pick = this.picked.get(c.uid);
    if (pick && c.windows.some((w) => w.id === pick.windowId))
      for (const w of c.windows) w.active = w.id === pick.windowId;
    else this.picked.delete(c.uid);
    const live = new Set<string>();
    for (const w of e.windows)
      for (const p of w.panes) {
        live.add(p.id);
        terminals.noteSize(e.connId, p.id, p.width, p.height);
      }
    terminals.prune(e.connId, live);
    this.forgetPanes(e.connId, live);
    const known = c.opening && this.knownPanes.get(c.uid);
    const fresh = known && [...live].find((id) => !known.has(id));
    if (fresh) this.opened(c, fresh);
    c.lastPane = activePane(c)?.id ?? c.lastPane;
    this.settleDrafts(c, typedFor, live);
  }

  /**
   * Drop the drafts of panes that are gone. After (re)connecting the panes may all be new ones
   * (the session was created, or the server restarted): what was typed for the pane in view then
   * moves to the one that took its place.
   */
  private settleDrafts(c: Conn, typedFor: string, live: Set<string>): void {
    if (this.reattached.delete(c.uid) && !live.has(typedFor)) {
      const d = c.drafts[typedFor];
      if (d?.text && !c.drafts[c.lastPane]?.text) c.drafts[c.lastPane] = d;
    }
    for (const id of Object.keys(c.drafts))
      if (
        !live.has(id) &&
        id !== NEW_WINDOW &&
        !(this.editor?.uid === c.uid && this.editor.paneId === id)
      )
        delete c.drafts[id];
  }

  /**
   * Debounced client resize for a connection. A size already sent isn't sent again unless
   * `again`: something else attached to the session has since changed the window's size.
   */
  requestResize(
    connId: string,
    cols: number,
    rows: number,
    again = false,
  ): void {
    const prev = this.lastSize.get(connId);
    if (!again && prev?.sent && prev.cols === cols && prev.rows === rows)
      return;
    this.lastSize.set(connId, { cols, rows, sent: false });
    clearTimeout(this.resizeTimers.get(connId));
    this.resizeTimers.set(
      connId,
      setTimeout(() => {
        this.resizeTimers.delete(connId);
        const s = this.lastSize.get(connId);
        if (s) this.sendResize(connId, s.cols, s.rows);
      }, RESIZE_DEBOUNCE_MS),
    );
  }

  private sendResize(connId: string, cols: number, rows: number): void {
    const c = this.byId(connId);
    if (!c || c.status !== "connected") return;
    this.lastSize.set(connId, { cols, rows, sent: true });
    api.resize(connId, cols, rows).catch((e) => this.flash(errText(e)));
  }

  async tmux(c: Conn, action: TmuxAction): Promise<void> {
    const connId = c.id;
    if (!connId) return;
    // Selections apply at once, so tab / pane switches feel instant.
    let pick: { windowId: string } | undefined;
    if (action.type === "selectWindow") {
      if (c.opening) {
        // Something was already entered for the new window: let it arrive first.
        if (c.opening.length || c.drafts[NEW_WINDOW]) return;
        this.opened(c, null);
      }
      for (const w of c.windows) w.active = w.id === action.windowId;
      pick = { windowId: action.windowId };
      this.picked.set(c.uid, pick);
    } else if (action.type === "selectPane") {
      const w = activeWindow(c);
      if (w) for (const p of w.panes) p.active = p.id === action.paneId;
    }
    if (c.status !== "connected") return; // a picked window is selected once it is back
    const run = (this.actions.get(connId) ?? Promise.resolve()).then(() =>
      api.tmuxAction(connId, action),
    );
    this.actions.set(
      connId,
      run.catch(() => {}),
    );
    try {
      await run;
    } catch (e) {
      this.flash(errText(e));
      if (action.type === "newWindow") this.opened(c, null);
    } finally {
      if (pick && this.picked.get(c.uid) === pick && c.status === "connected")
        this.picked.delete(c.uid);
    }
  }

  selectWindowAt(position: number): void {
    const c = this.shown;
    const w = c?.windows[position];
    if (c && w) void this.tmux(c, { type: "selectWindow", windowId: w.id });
  }

  newWindow(): void {
    const c = this.shown;
    if (c?.status !== "connected" || c.opening) return;
    const known = new Set(c.windows.flatMap((w) => w.panes.map((p) => p.id)));
    this.knownPanes.set(c.uid, known);
    c.opening = [];
    void this.tmux(c, { type: "newWindow" });
    setTimeout(() => {
      if (this.knownPanes.get(c.uid) === known) this.opened(c, null);
    }, OPENING_LIMIT_MS);
  }

  /**
   * The new window is there (`paneId`), or isn't coming (null): hand over what was entered for
   * it. Without a window it goes back to the input line, unsent.
   */
  private opened(c: Conn, paneId: string | null): void {
    const lines = c.opening;
    if (!lines) return;
    c.opening = null;
    this.knownPanes.delete(c.uid);
    const typed = c.drafts[NEW_WINDOW];
    delete c.drafts[NEW_WINDOW];
    if (paneId) {
      for (const line of lines) void this.sendOrKeep(line, c, paneId);
      if (typed) c.drafts[paneId] = typed;
    } else {
      const text = [this.draft(c), ...lines, typed?.text].filter(Boolean);
      if (text.length > (this.draft(c) ? 1 : 0))
        this.setDraft(c, text.join("\n"));
    }
    // The popup editor, if it was opened meanwhile, goes with the text.
    if (this.editor?.uid === c.uid && this.editor.paneId === NEW_WINDOW)
      this.editor.paneId = paneId ?? this.draftKey(c);
  }

  /** Send a composer line to the shown connection's active pane, or to pane `to` of `c`. */
  async send(
    raw: string,
    c: Conn | undefined = this.shown,
    to: string | undefined = c && activePane(c)?.id,
  ): Promise<boolean> {
    if (!c?.id || !to || c.status !== "connected") return false;
    try {
      await this.deliver(raw, c, c.id, to);
      return true;
    } catch (e) {
      this.flash(errText(e));
      return false;
    }
  }

  private async deliver(
    raw: string,
    c: Conn,
    connId: string,
    paneId: string,
  ): Promise<void> {
    // Trailing newlines/spaces would land in the program's input (e.g. an extra line in
    // Claude Code's prompt) before the Enter; Send means "this, then Enter".
    const text = raw.replace(/\s+$/, "");
    // Anything but one short plain line goes as a paste (typed as a key, a tab would complete a
    // word): the backend uses tmux `paste-buffer -p`, which adds bracketed-paste markers only
    // if the pane's program asked for them.
    const bracketed = text.length > 200 || /[\x00-\x1f\x7f]/.test(text);
    this.noteInput(connId, paneId);
    // Before the answer, so that ↑ right after Enter finds this line and not the one before.
    if (text.trim() && c.history[c.history.length - 1] !== text) {
      c.history.push(text);
      if (c.history.length > HISTORY_MAX)
        c.history.splice(0, c.history.length - HISTORY_MAX);
    }
    await this.queueJob(connId, () =>
      api.sendInput(connId, paneId, text, bracketed, true),
    );
    terminals.get(connId, paneId)?.term.scrollToBottom();
  }

  // ---- composer draft and local history ----
  // Components get the Conn as a prop and must not mutate it; these do it on their behalf.

  /** The pane the input line writes to; the last one shown while there is no layout. */
  draftKey(c: Conn): string {
    if (c.opening) return NEW_WINDOW;
    return activePane(c)?.id ?? c.lastPane;
  }

  draft(c: Conn, paneId = this.draftKey(c)): string {
    return c.drafts[paneId]?.text ?? "";
  }

  /** Set a pane's unsent text (and stop browsing history). */
  setDraft(c: Conn, text: string, paneId = this.draftKey(c)): void {
    if (text) c.drafts[paneId] = { ...NO_DRAFT, text };
    else delete c.drafts[paneId];
  }

  /** Send a pane's draft, which is cleared right away. */
  async sendDraft(c: Conn, paneId = this.draftKey(c)): Promise<void> {
    if (!c.id || c.status !== "connected") return;
    const text = this.draft(c, paneId);
    this.setDraft(c, "", paneId);
    // At once: quitting right after Enter must not bring the text back.
    if (this.reopened) {
      this.toSave = $state.snapshot(this.openState()) as OpenState;
      this.saveOpen();
    }
    if (paneId === NEW_WINDOW) c.opening?.push(text);
    else await this.sendOrKeep(text, c, paneId);
  }

  /**
   * Text that couldn't be sent goes back to the input line. If something else has been typed
   * there by now, it stays in the history and the notice says so.
   */
  private async sendOrKeep(
    text: string,
    c: Conn,
    paneId: string,
  ): Promise<void> {
    if (!c.id) return;
    try {
      await this.deliver(text, c, c.id, paneId);
    } catch (e) {
      const free = !this.draft(c, paneId);
      if (free) this.setDraft(c, text, paneId);
      this.flash(
        free || !text.trim()
          ? errText(e)
          : `${errText(e)}\nNot sent, still in the history (↑): ${text}`,
      );
    }
  }

  /** ↑ at the first line: show the previous history entry. False if there is none. */
  historyBack(c: Conn): boolean {
    const d = c.drafts[this.draftKey(c)] ?? NO_DRAFT;
    const i = d.histIdx === null ? c.history.length - 1 : d.histIdx - 1;
    if (i < 0) return false;
    c.drafts[this.draftKey(c)] = {
      text: c.history[i],
      histIdx: i,
      histDraft: d.histIdx === null ? d.text : d.histDraft,
    };
    return true;
  }

  /** ↓ at the last line while browsing history: the next entry, or back to the draft. */
  historyForward(c: Conn): boolean {
    const d = c.drafts[this.draftKey(c)];
    if (!d || d.histIdx === null) return false;
    const i = d.histIdx + 1;
    if (i < c.history.length)
      c.drafts[this.draftKey(c)] = { ...d, text: c.history[i], histIdx: i };
    else this.setDraft(c, d.histDraft);
    return true;
  }

  /** Open the shown pane's draft in the popup editor. */
  openEditor(): void {
    const c = this.shown;
    if (c) this.editor = { uid: c.uid, paneId: this.draftKey(c) };
  }

  /** Close the popup editor; the text stays in the input line. */
  closeEditor(): void {
    this.editor = null;
    this.takeFocusNow();
  }

  // ---- find in the terminal ----

  /** ⌘F: open the find bar (it takes the focus itself), with the selected text if any. */
  openFind(): void {
    const c = this.shown;
    const p = c && activePane(c);
    if (!c?.id || !p) return;
    const sel = terminals.get(c.id, p.id)?.term.getSelection() ?? "";
    if (sel && !sel.includes("\n")) this.findText = sel;
    this.finding = true;
  }

  closeFind(): void {
    this.finding = false;
    this.takeFocusNow();
  }

  /** Dismiss the notice and go back to typing. */
  dismissNotice(): void {
    clearTimeout(this.noticeTimer);
    this.notice = null;
    this.takeFocusNow();
  }

  private takeFocusNow(): void {
    if (this.raw) this.focusTerminal();
    else this.focusComposer();
  }

  /** Send raw bytes (quick keys) to the shown connection's active pane. */
  sendRaw(data: string): void {
    const c = this.shown;
    const p = c && activePane(c);
    if (!c?.id || !p || c.status !== "connected" || c.opening) return;
    this.queueRaw(c.id, p.id, data);
  }

  // ---- ordered input ----
  // Tauri runs commands concurrently, so two un-awaited sends can reach tmux in either
  // order. Every send for a connection goes through one queue. While a send is in flight,
  // further raw keys for the same pane are merged into one chunk, so typing in raw mode
  // never waits a round trip per key and keys always arrive in order.
  private sendQueues = new Map<string, SendItem[]>();
  private sendBusy = new Set<string>();

  private queueRaw(connId: string, paneId: string, data: string): void {
    this.noteInput(connId, paneId);
    const q = this.sendQueues.get(connId) ?? [];
    const last = q[q.length - 1];
    if (last?.kind === "raw" && last.paneId === paneId) last.data += data;
    else q.push({ kind: "raw", paneId, data });
    this.sendQueues.set(connId, q);
    void this.pump(connId);
  }

  private queueJob(connId: string, run: () => Promise<void>): Promise<void> {
    return new Promise<void>((resolve, reject) => {
      const q = this.sendQueues.get(connId) ?? [];
      q.push({ kind: "job", run, resolve, reject });
      this.sendQueues.set(connId, q);
      void this.pump(connId);
    });
  }

  private async pump(connId: string): Promise<void> {
    if (this.sendBusy.has(connId)) return;
    this.sendBusy.add(connId);
    try {
      for (;;) {
        const item = this.sendQueues.get(connId)?.shift();
        if (!item) break;
        if (item.kind === "raw") {
          try {
            await api.sendRaw(connId, item.paneId, item.data);
          } catch (e) {
            this.flash(errText(e));
          }
        } else {
          try {
            await item.run();
            item.resolve();
          } catch (e) {
            item.reject(e);
          }
        }
      }
    } finally {
      this.sendBusy.delete(connId);
      if (!this.sendQueues.get(connId)?.length) this.sendQueues.delete(connId);
    }
  }

  /** Whether the shown pane wants application-cursor arrow keys (ESC O A instead of ESC [ A). */
  appCursor(): boolean {
    const c = this.shown;
    const p = c && activePane(c);
    return !!(
      c?.id &&
      p &&
      terminals.get(c.id, p.id)?.term.modes.applicationCursorKeysMode
    );
  }
}

export const app = new AppStore();
