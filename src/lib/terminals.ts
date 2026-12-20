// Registry of xterm.js instances, one per (connection, pane). Terminals are created lazily the
// first time a pane is shown, kept while the user switches windows/panes, and disposed when the
// pane disappears from the layout or the connection is closed. Output for panes that have no
// terminal yet is buffered (bounded) and flushed on creation.
//
// Deliberately framework-free: the hot path (output events -> term.write) never touches Svelte
// reactivity. The UI learns about alternate-screen switches through `hooks.onAltChange`.
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import type { RestoreEvent } from "./api";
import { b64ToBytes } from "./api";
import { presetById } from "./themes";
import { fontById, fontSize } from "./fonts";

export interface TermEntry {
  key: string;
  connId: string;
  paneId: string;
  term: Terminal;
  fit: FitAddon;
  /** Host element the terminal is opened into; moved between containers when re-shown. */
  el: HTMLDivElement;
  alternate: boolean;
}

export interface TerminalHooks {
  /** Whether keystrokes typed into this pane's terminal should go to the server. */
  isRaw(connId: string, paneId: string): boolean;
  /** The pane switched to / from the alternate screen. */
  onAltChange(connId: string, paneId: string, alternate: boolean): void;
  /** A key was typed into the terminal while in composer mode: move focus to the composer. */
  redirectToComposer(): void;
  /** Raw-mode keystrokes / data. */
  onData(connId: string, paneId: string, data: string): void;
  /** Live output of a pane (not restores), for activity and bell detection. */
  onOutput(connId: string, paneId: string, bytes: Uint8Array): void;
}

const MAX_PENDING = 2 * 1024 * 1024;
const keyOf = (connId: string, paneId: string) => `${connId}\u0000${paneId}`;

interface Pending {
  chunks: (Uint8Array | string)[];
  size: number;
  /** A restore was seen, so the buffer holds a full redraw and no restore must be requested. */
  restored: boolean;
}

class TerminalRegistry {
  private entries = new Map<string, TermEntry>();
  private pending = new Map<string, Pending>();
  private closed = new Set<string>();
  hooks: TerminalHooks | null = null;
  /** Colours for every terminal (see themes.ts); set by the store from the settings. */
  private theme: ITheme = presetById(null).theme;
  /** Font for every terminal (see fonts.ts); set by the store from the settings. */
  private fontFamily = fontById(null).css;
  private fontSize = fontSize(null);

  /** Switch all terminals, open or hidden, to `theme`; new ones are created with it. */
  setTheme(theme: ITheme): void {
    if (theme === this.theme) return;
    this.theme = theme;
    for (const entry of this.entries.values()) entry.term.options.theme = theme;
  }

  /** Switch all terminals to `family` / `size`; the view refits the visible one. */
  setFont(family: string, size: number): void {
    if (family === this.fontFamily && size === this.fontSize) return;
    this.fontFamily = family;
    this.fontSize = size;
    for (const entry of this.entries.values()) {
      entry.term.options.fontFamily = family;
      entry.term.options.fontSize = size;
    }
  }

  get(connId: string, paneId: string): TermEntry | undefined {
    return this.entries.get(keyOf(connId, paneId));
  }

  /** Get or create the terminal for a pane and open it inside `container` (visible). */
  attach(
    connId: string,
    paneId: string,
    container: HTMLElement,
  ): { entry: TermEntry; fresh: boolean; needsRestore: boolean } {
    const key = keyOf(connId, paneId);
    let entry = this.entries.get(key);
    let fresh = false;
    let needsRestore = false;
    if (!entry) {
      entry = this.create(connId, paneId);
      fresh = true;
    }
    for (const child of Array.from(container.children)) {
      if (child !== entry.el) child.remove();
    }
    if (entry.el.parentElement !== container) container.appendChild(entry.el);
    if (fresh) {
      entry.term.open(entry.el);
      const p = this.pending.get(key);
      this.pending.delete(key);
      if (p) for (const c of p.chunks) entry.term.write(c);
      needsRestore = !p?.restored;
      this.syncAlt(entry);
    } else {
      entry.term.refresh(0, entry.term.rows - 1);
    }
    return { entry, fresh, needsRestore };
  }

  output(connId: string, paneId: string, dataB64: string): void {
    if (this.closed.has(connId)) return;
    const key = keyOf(connId, paneId);
    const bytes = b64ToBytes(dataB64);
    this.hooks?.onOutput(connId, paneId, bytes);
    const entry = this.entries.get(key);
    if (entry) {
      entry.term.write(bytes);
      return;
    }
    const p = this.pending.get(key) ?? { chunks: [], size: 0, restored: false };
    p.chunks.push(bytes);
    p.size += bytes.length;
    // Bounded: drop the oldest chunks; the pane will be restored on creation instead.
    while (p.size > MAX_PENDING && p.chunks.length > 1) {
      const c = p.chunks.shift()!;
      p.size -= typeof c === "string" ? c.length : c.length;
      p.restored = false;
    }
    this.pending.set(key, p);
  }

  restore(e: RestoreEvent): void {
    if (this.closed.has(e.connId)) return;
    const key = keyOf(e.connId, e.paneId);
    // The backend's restore data is self-contained: normal screen, then (if active) the
    // switch to the alternate screen and its contents, then the pane's terminal modes.
    // Writing it as-is reproduces the pane, so the UI must not switch buffers itself.
    const pre = "";
    const post = `\x1b[${e.cursorY + 1};${e.cursorX + 1}H`;
    const data = b64ToBytes(e.dataB64);
    const entry = this.entries.get(key);
    if (entry) {
      entry.term.reset();
      if (pre) entry.term.write(pre);
      entry.term.write(data);
      entry.term.write(post, () => this.syncAlt(entry));
      return;
    }
    this.pending.set(key, {
      chunks: pre ? [pre, data, post] : [data, post],
      size: data.length,
      restored: true,
    });
  }

  /** Dispose terminals and buffers of panes that are no longer in the layout. */
  prune(connId: string, livePaneIds: Set<string>): void {
    for (const [key, entry] of this.entries) {
      if (entry.connId === connId && !livePaneIds.has(entry.paneId))
        this.disposeKey(key);
    }
    const prefix = connId + "\u0000";
    for (const key of this.pending.keys()) {
      if (key.startsWith(prefix) && !livePaneIds.has(key.slice(prefix.length)))
        this.pending.delete(key);
    }
  }

  /** Dispose everything belonging to a connection and ignore its later events. */
  disposeConn(connId: string): void {
    this.closed.add(connId);
    for (const [key, entry] of this.entries)
      if (entry.connId === connId) this.disposeKey(key);
    const prefix = connId + "\u0000";
    for (const key of this.pending.keys())
      if (key.startsWith(prefix)) this.pending.delete(key);
  }

  private disposeKey(key: string) {
    const entry = this.entries.get(key);
    if (!entry) return;
    this.entries.delete(key);
    entry.term.dispose();
    entry.el.remove();
  }

  private syncAlt(entry: TermEntry) {
    const alt = entry.term.buffer.active.type === "alternate";
    if (alt === entry.alternate) return;
    entry.alternate = alt;
    this.hooks?.onAltChange(entry.connId, entry.paneId, alt);
  }

  private create(connId: string, paneId: string): TermEntry {
    const term = new Terminal({
      fontFamily: this.fontFamily,
      fontSize: this.fontSize,
      lineHeight: 1.15,
      theme: this.theme,
      scrollback: 5000,
      cursorBlink: false,
      cursorStyle: "block",
      cursorInactiveStyle: "outline",
      allowProposedApi: false,
      macOptionClickForcesSelection: true,
      minimumContrastRatio: 3,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    const el = document.createElement("div");
    el.className = "term-host";
    const entry: TermEntry = {
      key: keyOf(connId, paneId),
      connId,
      paneId,
      term,
      fit,
      el,
      alternate: false,
    };

    // xterm draws no cursor until the terminal has been focused or switched screens once. In
    // composer mode it is rarely focused, so mark the cursor initialised with a no-op "use the
    // normal screen" on the still-empty terminal; the inactive (outlined) cursor then shows where
    // the remote cursor is. It is queued before any restore / output, so it never alters them.
    term.write("\x1b[?47l");

    // tmux is the terminal the remote program talks to and already answers its queries.
    // Swallow the queries in the forwarded output so xterm doesn't answer a second time
    // (its replies would otherwise be injected into the pane as keystrokes in raw mode).
    const swallow = () => true;
    term.parser.registerCsiHandler({ final: "c" }, swallow); // DA1
    term.parser.registerCsiHandler({ prefix: ">", final: "c" }, swallow); // DA2
    term.parser.registerCsiHandler({ prefix: "=", final: "c" }, swallow); // DA3
    term.parser.registerCsiHandler(
      { final: "n" },
      (p) => p[0] === 5 || p[0] === 6,
    ); // DSR / CPR
    term.parser.registerCsiHandler({ prefix: "?", final: "n" }, swallow);
    term.parser.registerCsiHandler({ intermediates: "$", final: "p" }, swallow); // DECRQM
    term.parser.registerCsiHandler(
      { prefix: "?", intermediates: "$", final: "p" },
      swallow,
    );
    term.parser.registerCsiHandler({ prefix: ">", final: "q" }, swallow); // XTVERSION
    term.parser.registerDcsHandler({ intermediates: "$", final: "q" }, swallow); // DECRQSS
    for (const osc of [4, 10, 11, 12])
      term.parser.registerOscHandler(osc, (data) => data.includes("?"));

    term.buffer.onBufferChange(() => this.syncAlt(entry));
    term.onWriteParsed(() => this.syncAlt(entry));

    term.onData((data) => {
      if (this.hooks?.isRaw(connId, paneId))
        this.hooks.onData(connId, paneId, data);
    });
    term.attachCustomKeyEventHandler((ev) => {
      if (ev.type !== "keydown" || !this.hooks) return true;
      if (this.hooks.isRaw(connId, paneId)) return true;
      // Composer mode: keep copy / select-all on the terminal, send everything else to the
      // composer. Focus moves during keydown, so the character (or a paste) lands there.
      if (["Meta", "Shift", "Control", "Alt", "CapsLock"].includes(ev.key))
        return false;
      if (ev.metaKey && (ev.key === "c" || ev.key === "a")) return true;
      this.hooks.redirectToComposer();
      return false;
    });

    this.entries.set(entry.key, entry);
    return entry;
  }
}

export const terminals = new TerminalRegistry();
