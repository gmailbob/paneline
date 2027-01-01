// Registry of xterm.js instances, one per (connection, pane). Terminals are created lazily the
// first time a pane is shown, kept while the user switches windows/panes, and disposed when the
// pane disappears from the layout or the connection is closed. Output for panes that have no
// terminal yet is buffered (bounded) and flushed on creation.
//
// Deliberately framework-free: the hot path (output events -> term.write) never touches Svelte
// reactivity. The UI learns about alternate-screen switches through `hooks.onAltChange`.
//
// A terminal here mirrors a tmux pane by replaying its raw output, which only works while both
// have the same size: on a size change tmux and xterm each reflow their own copy, the copies
// differ, and whatever the program repaints next lands in the wrong place. So after a size
// change the pane is redrawn from tmux's copy (`resize`, `noteSize`, `TermEntry.stale`).
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import type { RestoreEvent } from "./api";
import { b64ToBytes } from "./api";
import { presetById } from "./themes";
import { fontById, fontSize } from "./fonts";
import { linkProvider } from "./links";

export interface TermEntry {
  key: string;
  connId: string;
  paneId: string;
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  /** Told the position and number of matches while a search is on (output can change them). */
  onFound: ((index: number, count: number) => void) | null;
  /** Host element the terminal is opened into; moved between containers when re-shown. */
  el: HTMLDivElement;
  alternate: boolean;
  /** The pane changed size since it was last redrawn from tmux: what is shown may be wrong. */
  stale: boolean;
  /**
   * Number of the redraw being written, 0 when none. A redraw passes through the normal screen
   * on its way to the alternate one; those switches are ours, not the program's.
   */
  restoring: number;
  /** Output from before the pane was first shown is being written; old requests don't count. */
  replaying: boolean;
  /**
   * What the program asked of the mouse: a tracking mode (DECSET 9 / 1000 / 1002 / 1003) and SGR
   * coordinates (1006). In raw mode xterm does as asked. With the input line in use it isn't
   * told, so dragging selects text here, and only the wheel is passed on (see `create`).
   */
  mouse: { tracking: number | null; sgr: boolean };
  /** Wheel movement not yet turned into a report, in pixels. */
  wheel: number;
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
  /**
   * Text pasted in raw mode. Not sent as xterm would: only tmux knows for sure whether the
   * program wants pastes marked as such (xterm forgets it in a redraw), and unmarked lines
   * would each be entered on their own.
   */
  onPaste(connId: string, paneId: string, text: string): void;
  /** Live output of a pane (not restores), for activity and bell detection. */
  onOutput(connId: string, paneId: string, bytes: Uint8Array): void;
  /** A program asked to copy text (OSC 52). Requests to read the clipboard are ignored. */
  onCopy(connId: string, paneId: string, text: string): void;
  /** A link was ⌘-clicked. */
  onLink(url: string): void;
  /** The pane's size has settled after a change: ask the backend to redraw it. */
  onStale(connId: string, paneId: string): void;
  /**
   * The wheel turned over a program that takes the mouse while the input line is in use: mouse
   * reports for the program, which scrolls its own view.
   */
  onWheel(connId: string, paneId: string, data: string): void;
}

const MAX_PENDING = 2 * 1024 * 1024;
/** How long a pane's size must be stable before it is redrawn from tmux. */
const RESYNC_MS = 200;
/** Modes that make a terminal report the mouse to the program. */
const MOUSE_TRACKING = [9, 1000, 1002, 1003];
/** A private-mode number no program uses: marks the mode changes `syncMouse` writes itself. */
const OWN_MARK = 99999;
/** Wheel pixels per report: about one notch of a mouse wheel. */
const WHEEL_STEP = 40;
/** Reports sent for one wheel event at most. */
const WHEEL_MAX = 5;
/** Matches counted and highlighted at most. */
export const FIND_LIMIT = 5000;
/** Find results: all matches, and the current one (readable on light and dark presets). */
const FIND_COLORS = {
  light: { match: "#ffe08a", active: "#ff9d2e" },
  dark: { match: "#6b5518", active: "#c96f00" },
};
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
  /** Last known size of each pane, from layout snapshots. */
  private sizes = new Map<string, { cols: number; rows: number }>();
  /** Redraws waiting for a pane's size to settle. */
  private resyncs = new Map<string, ReturnType<typeof setTimeout>>();
  private restoreSeq = 0;
  hooks: TerminalHooks | null = null;
  /** Colours for every terminal (see themes.ts); set by the store from the settings. */
  private theme: ITheme = presetById(null).theme;
  private dark = false;
  /** Font for every terminal (see fonts.ts); set by the store from the settings. */
  private fontFamily = fontById(null).css;
  private fontSize = fontSize(null);

  /** Switch all terminals, open or hidden, to `theme`; new ones are created with it. */
  setTheme(theme: ITheme, dark: boolean): void {
    this.dark = dark;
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

  /**
   * Highlight `text` in a pane and go to the next (or previous) match, or with `fresh` to the
   * last one. `onFound` gets the position and number of matches, now and as they change.
   */
  find(
    connId: string,
    paneId: string,
    text: string,
    dir: "next" | "previous",
    fresh: boolean,
    onFound: (index: number, count: number) => void,
  ): void {
    const entry = this.get(connId, paneId);
    if (!entry) return;
    entry.onFound = onFound;
    if (fresh) entry.term.clearSelection();
    if (!text) {
      entry.search.clearDecorations();
      onFound(-1, 0);
      return;
    }
    const c = FIND_COLORS[this.dark ? "dark" : "light"];
    // The current match is also the selection, which is drawn over its decoration.
    entry.term.options.theme = {
      ...this.theme,
      selectionBackground: c.active,
      selectionInactiveBackground: c.active,
    };
    const options = {
      decorations: {
        matchBackground: c.match,
        matchOverviewRuler: c.match,
        activeMatchBackground: c.active,
        activeMatchColorOverviewRuler: c.active,
      },
    };
    if (dir === "next") entry.search.findNext(text, options);
    else entry.search.findPrevious(text, options);
  }

  /** Remove the highlights of a search. */
  endFind(connId: string, paneId: string): void {
    const entry = this.get(connId, paneId);
    if (!entry) return;
    entry.onFound = null;
    this.restFind(entry);
    entry.term.clearSelection();
  }

  private restFind(entry: TermEntry): void {
    entry.search.clearDecorations(); // also ends the addon's own updates
    if (entry.term.options.theme !== this.theme)
      entry.term.options.theme = this.theme;
  }

  private followLink(ev: MouseEvent, url: string): void {
    if (ev.metaKey && /^https?:\/\//i.test(url)) this.hooks?.onLink(url);
  }

  private showLink(el: HTMLElement, url: string | null): void {
    if (url) el.title = `${url}\n⌘-click to open`;
    else el.removeAttribute("title");
  }

  /** A layout snapshot gives this pane's size. If it changed, our copy of the pane is stale. */
  noteSize(connId: string, paneId: string, cols: number, rows: number): void {
    if (cols <= 0 || rows <= 0) return;
    const key = keyOf(connId, paneId);
    const was = this.sizes.get(key);
    this.sizes.set(key, { cols, rows });
    if (!was || (was.cols === cols && was.rows === rows)) return;
    const entry = this.entries.get(key);
    if (entry) entry.stale = true;
    // Never shown: drop what is buffered, the pane is redrawn when it is first shown.
    else this.pending.delete(key);
  }

  /** Size a pane's terminal to the pane; a change is followed by a redraw once it settles. */
  resize(entry: TermEntry, cols: number, rows: number): void {
    if (entry.term.cols === cols && entry.term.rows === rows) return;
    entry.term.resize(cols, rows);
    entry.stale = true;
    const { key, connId, paneId } = entry;
    clearTimeout(this.resyncs.get(key));
    this.resyncs.set(
      key,
      setTimeout(() => {
        this.resyncs.delete(key);
        this.hooks?.onStale(connId, paneId);
      }, RESYNC_MS),
    );
  }

  /**
   * Whether the pane needs a redraw now rather than after the settle delay (it just came into
   * view). Cancels the delayed one.
   */
  takeStale(connId: string, paneId: string): boolean {
    const key = keyOf(connId, paneId);
    clearTimeout(this.resyncs.get(key));
    this.resyncs.delete(key);
    return this.entries.get(key)?.stale ?? false;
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
      if (p) {
        const e = entry;
        e.replaying = true;
        for (const c of p.chunks) e.term.write(c);
        e.term.write("", () => (e.replaying = false));
      }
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
    const post = `\x1b[${e.cursorY + 1};${e.cursorX + 1}H`;
    const data = b64ToBytes(e.dataB64);
    const entry = this.entries.get(key);
    if (entry) {
      const { term } = entry;
      const seq = ++this.restoreSeq;
      entry.stale = false;
      entry.restoring = seq;
      const b = term.buffer.active;
      const scrolledUp = b.type === "normal" ? b.baseY - b.viewportY : 0;
      // The reset goes through the stream (RIS) rather than `term.reset()`: it then comes after
      // output still waiting to be parsed, and no blank frame is drawn before the contents.
      // It leaves a hidden cursor hidden; the redraw hides it again if it should be.
      term.write("\x1bc\x1b[?25h");
      term.write(data);
      term.write(post, () => {
        // A newer redraw has started, or the terminal is gone.
        if (entry.restoring !== seq || this.entries.get(key) !== entry) return;
        entry.restoring = 0;
        this.syncAlt(entry);
        this.syncMouse(e.connId, e.paneId);
        if (scrolledUp > 0 && term.buffer.active.type === "normal")
          term.scrollLines(-scrolledUp);
      });
      return;
    }
    this.pending.set(key, {
      chunks: [data, post],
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
    for (const key of this.sizes.keys()) {
      if (key.startsWith(prefix) && !livePaneIds.has(key.slice(prefix.length)))
        this.sizes.delete(key);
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
    for (const key of this.sizes.keys())
      if (key.startsWith(prefix)) this.sizes.delete(key);
  }

  private disposeKey(key: string) {
    const entry = this.entries.get(key);
    if (!entry) return;
    this.entries.delete(key);
    clearTimeout(this.resyncs.get(key));
    this.resyncs.delete(key);
    entry.term.dispose();
    entry.el.remove();
  }

  /**
   * Make xterm's mouse reporting match the mode: as the program asked in raw mode, off while the
   * input line is in use. Call when a pane comes into view or its mode changes.
   */
  syncMouse(connId: string, paneId: string): void {
    const entry = this.get(connId, paneId);
    if (!entry) return;
    const want = this.hooks?.isRaw(connId, paneId)
      ? entry.mouse.tracking
      : null;
    // Resetting any tracking mode turns reporting off.
    entry.term.write(
      want === null ? `\x1b[?1000;${OWN_MARK}l` : `\x1b[?${want};${OWN_MARK}h`,
    );
  }

  private syncAlt(entry: TermEntry) {
    if (entry.restoring) return;
    const alt = entry.term.buffer.active.type === "alternate";
    if (alt === entry.alternate) return;
    entry.alternate = alt;
    this.hooks?.onAltChange(entry.connId, entry.paneId, alt);
  }

  private create(connId: string, paneId: string): TermEntry {
    // At the pane's size from the start, so buffered output is laid out as tmux has it.
    const size = this.sizes.get(keyOf(connId, paneId));
    const el = document.createElement("div");
    el.className = "term-host";
    const term = new Terminal({
      ...size,
      fontFamily: this.fontFamily,
      fontSize: this.fontSize,
      lineHeight: 1.15,
      theme: this.theme,
      scrollback: 5000,
      cursorBlink: false,
      cursorStyle: "block",
      cursorInactiveStyle: "outline",
      allowProposedApi: true, // decorations, for the matches of a search
      linkHandler: {
        // Links that programs mark as such (OSC 8). The tooltip shows where they really go.
        activate: (ev, url) => this.followLink(ev, url),
        hover: (_ev, url) => this.showLink(el, url),
        leave: () => this.showLink(el, null),
      },
      macOptionClickForcesSelection: true,
      minimumContrastRatio: 3,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    const search = new SearchAddon({ highlightLimit: FIND_LIMIT });
    term.loadAddon(search);
    term.registerLinkProvider(
      linkProvider(
        term,
        (ev, url) => this.followLink(ev, url),
        (url) => this.showLink(el, url),
      ),
    );
    const entry: TermEntry = {
      key: keyOf(connId, paneId),
      connId,
      paneId,
      term,
      fit,
      search,
      onFound: null,
      el,
      alternate: false,
      stale: false,
      restoring: 0,
      replaying: false,
      mouse: { tracking: null, sgr: false },
      wheel: 0,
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

    // OSC 52: a program copies. Wrapped for tmux it arrives here unwrapped: xterm ends the outer
    // string at its first ESC.
    term.parser.registerOscHandler(52, (data) => {
      const payload = data.slice(data.indexOf(";") + 1);
      if (payload !== "?" && payload !== "" && !entry.replaying) {
        try {
          const text = new TextDecoder().decode(b64ToBytes(payload));
          this.hooks?.onCopy(connId, paneId, text);
        } catch {
          // Not base64.
        }
      }
      return true;
    });

    term.buffer.onBufferChange(() => this.syncAlt(entry));
    term.onWriteParsed(() => this.syncAlt(entry));

    this.keepMouse(entry);
    search.onDidChangeResults((r) =>
      entry.onFound?.(r.resultIndex, r.resultCount),
    );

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

  /**
   * Programs such as Codex ask the terminal to report the mouse to them, and xterm then stops
   * selecting text and scrolling. That is right in raw mode. While the input line is in use the
   * user is reading, so the request is noted but kept from xterm: dragging selects text, and the
   * wheel is passed on to the program from here.
   */
  private keepMouse(entry: TermEntry): void {
    const { term, el, connId, paneId } = entry;
    const isRaw = () => !!this.hooks?.isRaw(connId, paneId);

    const onMode = (set: boolean) => (params: (number | number[])[]) => {
      const ps = params.map((p) => (Array.isArray(p) ? p[0] : p));
      if (ps.includes(OWN_MARK)) return false; // from syncMouse: xterm acts on it
      if (ps.includes(1006)) entry.mouse.sgr = set;
      const tracking = ps.filter((p) => MOUSE_TRACKING.includes(p));
      if (tracking.length === 0) return false;
      entry.mouse.tracking = set ? tracking[tracking.length - 1] : null;
      if (!set || isRaw()) return false;
      if (tracking.length === ps.length) return true; // xterm never hears of it
      // Mixed with other modes, which xterm must see: let it act, then take the mouse back.
      queueMicrotask(() => this.syncMouse(connId, paneId));
      return false;
    };
    term.parser.registerCsiHandler({ prefix: "?", final: "h" }, onMode(true));
    term.parser.registerCsiHandler({ prefix: "?", final: "l" }, onMode(false));
    term.parser.registerEscHandler({ final: "c" }, () => {
      entry.mouse = { tracking: null, sgr: false }; // full reset
      return false;
    });

    el.addEventListener(
      "paste",
      (ev) => {
        if (!isRaw()) return;
        ev.preventDefault();
        ev.stopPropagation();
        const text = ev.clipboardData?.getData("text/plain");
        if (text) this.hooks?.onPaste(connId, paneId, text);
      },
      { capture: true },
    );
    // The search runs again with every output and would take the selection away: it rests from
    // here until the next step.
    el.addEventListener("mousedown", () => this.restFind(entry), {
      capture: true,
    });
    // A click that selects nothing leaves the input line ready to type in (moving the focus only
    // once a key is pressed is too late for an input method's first letter).
    el.addEventListener("mouseup", (ev) => {
      if (ev.button !== 0) return;
      setTimeout(() => {
        if (!isRaw() && !term.hasSelection()) this.hooks?.redirectToComposer();
      });
    });

    el.addEventListener(
      "wheel",
      (ev) => {
        const { tracking, sgr } = entry.mouse;
        // Raw mode: xterm reports it. Mode 9 reports clicks only.
        if (tracking === null || tracking === 9 || isRaw()) return;
        ev.preventDefault();
        ev.stopPropagation();
        const unit =
          ev.deltaMode === WheelEvent.DOM_DELTA_LINE
            ? WHEEL_STEP
            : ev.deltaMode === WheelEvent.DOM_DELTA_PAGE
              ? WHEEL_STEP * term.rows
              : 1;
        entry.wheel += ev.deltaY * unit;
        const steps = Math.trunc(entry.wheel / WHEEL_STEP);
        if (steps === 0) return;
        entry.wheel -= steps * WHEEL_STEP;
        // The cell under the pointer, counted from 1. Without SGR coordinates a report holds
        // them as single bytes, which stay plain ASCII up to 95.
        const box = (
          el.querySelector(".xterm-screen") ?? el
        ).getBoundingClientRect();
        const cell = (pos: number, length: number, count: number) =>
          Math.min(
            sgr ? count : Math.min(count, 95),
            Math.max(1, Math.floor((pos / (length || 1)) * count) + 1),
          );
        const col = cell(ev.clientX - box.left, box.width, term.cols);
        const row = cell(ev.clientY - box.top, box.height, term.rows);
        const button = steps < 0 ? 64 : 65; // wheel up / down
        const report = sgr
          ? `\x1b[<${button};${col};${row}M`
          : `\x1b[M${String.fromCharCode(32 + button, 32 + col, 32 + row)}`;
        this.hooks?.onWheel(
          connId,
          paneId,
          report.repeat(Math.min(Math.abs(steps), WHEEL_MAX)),
        );
      },
      { capture: true, passive: false },
    );
  }
}

export const terminals = new TerminalRegistry();
