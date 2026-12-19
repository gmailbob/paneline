// Browser-only mock backend for `npm run dev` outside Tauri. Never loaded inside the app
// (see backend.ts). It imitates the Rust side closely enough to exercise every UI path:
// two hosts, a session with two windows (one split, one pane on the alternate screen),
// echoing input, a failing Test, window actions and resizes.
//
// `?mockView=<name>` (see MOCK_VIEWS / runScenario below) puts the UI into one specific state so
// every screen can be screenshotted with headless Chrome, which can't click.
import type {
  ConnStatus,
  ConnTarget,
  HostDetails,
  HostEntry,
  LayoutEvent,
  OutputEvent,
  PaneInfo,
  RestoreEvent,
  SavedConnection,
  StateEvent,
  TestResult,
  TmuxAction,
  WindowInfo,
} from "./api";
import type { Api, Events } from "./backend";

type Listener<T> = (e: T) => void;

interface MockPane {
  id: string;
  title: string;
  command: string;
  alternate: boolean;
  line: string;
}
interface MockWindow {
  id: string;
  name: string;
  panes: MockPane[];
  activePane: number;
}
interface MockConn {
  id: string;
  session: string;
  windows: MockWindow[];
  active: number;
  cols: number;
  rows: number;
}

const enc = new TextEncoder();
function b64(s: string): string {
  const bytes = enc.encode(s);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin);
}

const delay = (ms: number) => new Promise((r) => setTimeout(r, ms));
const PROMPT = "\x1b[1;34m~/src/paneline\x1b[0m \x1b[32m❯\x1b[0m ";
/** Visible width of PROMPT (cursor column after it). */
const PROMPT_W = 17;

export const MOCK_VIEWS = [
  "default",
  "empty",
  "noHosts",
  "hostDetails",
  "testOk",
  "testError",
  "resolveError",
  "newConnection",
  "newConnectionPaste",
  "newConnectionTest",
  "connecting",
  "reconnecting",
  "error",
  "vim",
  "split",
  "manyWindows",
  "longNames",
  "closeArmed",
  "confirmKill",
  "sessionEnded",
  "notice",
  "multiConn",
] as const;
export type MockView = (typeof MOCK_VIEWS)[number];

function currentView(): MockView {
  const v = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("mockView");
  return (MOCK_VIEWS as readonly string[]).includes(v ?? "") ? (v as MockView) : "default";
}

const LONG_HOST = "build-runner-eu-west-1-c5-9xlarge-0042.ci.example-corporation.internal";
const LONG_SAVED = "Analytics warehouse — primary (eu-central-1, read-only replica)";
const LONG_SESSION = "release-2026.12-hotfix_branch";

const SSH_ERROR = [
  "Warning: Permanently added 'bastion.example.internal' (ED25519) to the list of known hosts.",
  "channel 0: open failed: connect failed: Name or service not known",
  "stdio forwarding failed",
  "kex_exchange_identification: Connection closed by remote host",
  "Connection closed by UNKNOWN port 65535",
].join("\n");
const RESOLVE_ERROR = [
  "/Users/bob/.ssh/config line 14: Bad configuration option: identityfle",
  "/Users/bob/.ssh/config: terminating, 1 bad configuration options",
].join("\n");
const RECONNECT_MESSAGE =
  "Connection to devbox.corp.example.com closed by remote host.\nclient_loop: send disconnect: Broken pipe";

export function createMockBackend(): { api: Api; events: Events } {
  const listeners = {
    output: new Set<Listener<OutputEvent>>(),
    state: new Set<Listener<StateEvent>>(),
    layout: new Set<Listener<LayoutEvent>>(),
    restore: new Set<Listener<RestoreEvent>>(),
  };
  function on<T>(set: Set<Listener<T>>, cb: Listener<T>) {
    set.add(cb);
    return Promise.resolve(() => {
      set.delete(cb);
    });
  }

  const view = currentView();
  const alias = (name: string): HostEntry => ({ id: `ssh:${name}`, name, source: "sshConfig", target: { kind: "alias", alias: name } });
  const sshConfigHosts: HostEntry[] =
    view === "noHosts"
      ? []
      : view === "longNames"
        ? [alias("devbox"), alias(LONG_HOST), alias("gpu-box")]
        : view === "resolveError"
          ? [alias("devbox"), alias("broken")]
          : [alias("devbox")];
  let saved: SavedConnection[] = view === "noHosts" ? [] : [
    {
      id: "saved-1",
      name: "staging",
      target: {
        kind: "manual",
        host: "staging.example.internal",
        user: "deploy",
        port: 2222,
        identityFile: "~/.ssh/id_ed25519",
        proxyJump: "bastion",
        options: [],
      },
    },
    ...(view === "longNames"
      ? [
          {
            id: "saved-2",
            name: LONG_SAVED,
            target: {
              kind: "manual",
              host: "warehouse-primary.analytics.eu-central-1.example-corporation.internal",
              user: "readonly_analytics_service",
              port: 5022,
              identityFile: "~/.ssh/keys/analytics/warehouse-readonly-2026-rotation.ed25519",
              proxyJump: "jump-user@bastion-a.eu-central-1.example-corporation.internal:2222",
              options: [],
            },
          } satisfies SavedConnection,
        ]
      : []),
  ];
  const conns = new Map<string, MockConn>();
  let seq = 1;
  let paneSeq = 1;
  let winSeq = 1;

  const newPane = (command = "zsh"): MockPane => ({
    id: `%${paneSeq++}`,
    title: "bob@devbox",
    command,
    alternate: false,
    line: "",
  });

  function paneSizes(c: MockConn, w: MockWindow): { width: number; height: number }[] {
    if (w.panes.length === 1) return [{ width: c.cols, height: c.rows }];
    const left = Math.floor((c.cols - 1) / 2);
    return w.panes.map((_, i) => ({ width: i === 0 ? left : c.cols - left - 1, height: c.rows }));
  }

  function emitLayout(c: MockConn) {
    const windows: WindowInfo[] = c.windows.map((w, wi) => {
      const sizes = paneSizes(c, w);
      const panes: PaneInfo[] = w.panes.map((p, pi) => ({
        id: p.id,
        index: pi,
        active: pi === w.activePane,
        width: sizes[pi].width,
        height: sizes[pi].height,
        title: p.title,
        currentCommand: p.command,
      }));
      return { id: w.id, index: wi, name: w.name, active: wi === c.active, panes };
    });
    const e: LayoutEvent = { connId: c.id, sessionName: c.session, windows };
    listeners.layout.forEach((cb) => cb(e));
  }
  function emitState(connId: string, status: ConnStatus, message: string | null = null) {
    listeners.state.forEach((cb) => cb({ connId, status, message }));
  }
  function out(c: MockConn, p: MockPane, s: string) {
    const e: OutputEvent = { connId: c.id, paneId: p.id, dataB64: b64(s) };
    listeners.output.forEach((cb) => cb(e));
  }
  function restore(c: MockConn, p: MockPane, data: string, cursorX: number, cursorY: number) {
    const e: RestoreEvent = { connId: c.id, paneId: p.id, dataB64: b64(data), cursorX, cursorY, alternate: p.alternate };
    listeners.restore.forEach((cb) => cb(e));
  }

  function vimScreen(c: MockConn): string {
    const lines = [
      "\x1b[1mfn\x1b[0m \x1b[34mmain\x1b[0m() {",
      '    \x1b[35mprintln!\x1b[0m(\x1b[32m"hello from paneline"\x1b[0m);',
      "}",
    ];
    const rows: string[] = [];
    for (let i = 0; i < c.rows - 1; i++) rows.push(lines[i] ?? "\x1b[34m~\x1b[0m");
    rows.push(`\x1b[7m src/main.rs                                   1,1  All \x1b[0m`);
    return rows.join("\r\n");
  }

  function lsOutput(): string {
    return [
      "\x1b[1;34msrc\x1b[0m  \x1b[1;34msrc-tauri\x1b[0m  \x1b[1;34mstatic\x1b[0m  DESIGN.md  package.json  vite.config.js",
    ].join("\r\n");
  }

  function initialScreens(c: MockConn) {
    const [w1, w2, ...rest] = c.windows;
    const shell = [
      "Last login: Fri Dec 18 09:12:44 2026 from 10.0.0.7",
      PROMPT + "ls",
      lsOutput(),
      PROMPT + "git log --oneline -3",
      "\x1b[33m4f2a9c1\x1b[0m (\x1b[1;36mHEAD -> \x1b[1;32mmain\x1b[0m) ui: composer and raw mode",
      "\x1b[33m91be03d\x1b[0m tmux: control-mode parser",
      "\x1b[33m0c7d5e2\x1b[0m ssh: resolve hosts via ssh -G",
      PROMPT,
    ];
    restore(c, w1.panes[0], shell.join("\r\n"), PROMPT_W, shell.length - 1);
    for (const w of rest) restore(c, w.panes[0], PROMPT, PROMPT_W, 0);
    if (!w2) return;
    const log = [
      PROMPT + "tail -f /var/log/app.log",
      "\x1b[2m09:14:02\x1b[0m \x1b[32mINFO\x1b[0m  server started on 127.0.0.1:8080",
      "\x1b[2m09:14:05\x1b[0m \x1b[32mINFO\x1b[0m  GET /health 200 0.4ms",
      "\x1b[2m09:14:11\x1b[0m \x1b[33mWARN\x1b[0m  slow query (212ms): SELECT * FROM jobs",
      "\x1b[2m09:14:19\x1b[0m \x1b[31mERROR\x1b[0m connection reset by peer",
      "",
    ];
    restore(c, w2.panes[0], log.join("\r\n"), 0, log.length - 1);
    restore(c, w2.panes[1], vimScreen(c), 0, 0);
  }

  function prompt(c: MockConn, p: MockPane, cmd: string) {
    const t = cmd.trim();
    if (t === "vim" || t === "htop" || t === "less") {
      p.alternate = true;
      p.command = t;
      out(c, p, "\x1b[?1049h\x1b[H\x1b[2J" + vimScreen(c) + "\x1b[H");
      emitLayout(c);
      return;
    }
    if (t === "clear") return out(c, p, "\x1b[H\x1b[2J" + PROMPT);
    if (t === "ls") return out(c, p, lsOutput() + "\r\n" + PROMPT);
    if (t === "") return out(c, p, PROMPT);
    out(c, p, `\x1b[2mmock: ran ${JSON.stringify(t.length > 60 ? t.slice(0, 60) + "…" : t)}\x1b[0m\r\n` + PROMPT);
  }

  function find(connId: string, paneId: string) {
    const c = conns.get(connId);
    if (!c) throw new Error(`unknown connection ${connId}`);
    for (const w of c.windows) {
      const p = w.panes.find((x) => x.id === paneId);
      if (p) return { c, w, p };
    }
    throw new Error(`unknown pane ${paneId}`);
  }

  const targetName = (t: ConnTarget) => (t.kind === "alias" ? t.alias : t.host);

  const api: Api = {
    listHosts: async () => [
      ...sshConfigHosts,
      ...saved.map((s): HostEntry => ({ id: s.id, name: s.name, source: "saved", target: s.target })),
    ],
    resolveHost: async (target: ConnTarget): Promise<HostDetails> => {
      await delay(120);
      if (target.kind === "alias" && target.alias === "broken") throw RESOLVE_ERROR;
      if (target.kind === "alias")
        return { hostname: "devbox.corp.example.com", user: "bob", port: 22, identityFiles: ["~/.ssh/id_ed25519"], proxyJump: null };
      return {
        hostname: target.host,
        user: target.user ?? "bob",
        port: target.port ?? 22,
        identityFiles: target.identityFile ? [target.identityFile] : ["~/.ssh/id_ed25519", "~/.ssh/id_rsa"],
        proxyJump: target.proxyJump,
      };
    },
    parseSshCommand: async (cmdline: string): Promise<ConnTarget> => {
      const words = cmdline.trim().split(/\s+/).filter(Boolean);
      if (words[0] === "ssh") words.shift();
      let host: string | null = null;
      let user: string | null = null;
      let port: number | null = null;
      let identityFile: string | null = null;
      let proxyJump: string | null = null;
      for (let i = 0; i < words.length; i++) {
        const w = words[i];
        if (w === "-p") port = Number(words[++i]);
        else if (w === "-i") identityFile = words[++i];
        else if (w === "-l") user = words[++i];
        else if (w === "-J") proxyJump = words[++i];
        else if (w.startsWith("-")) throw `unsupported ssh option: ${w}`;
        else if (host) throw "a remote command is not allowed";
        else if (w.includes("@")) [user, host] = w.split("@", 2);
        else host = w;
      }
      if (!host) throw "no host in command";
      if (!user && !port && !identityFile && !proxyJump && host === "devbox") return { kind: "alias", alias: host };
      return { kind: "manual", host, user, port, identityFile, proxyJump, options: [] };
    },
    saveConnection: async (conn: SavedConnection) => {
      const s = { ...conn, id: conn.id || `saved-${Date.now()}` };
      saved = [...saved.filter((x) => x.id !== s.id), s];
      return s;
    },
    deleteConnection: async (id: string) => {
      saved = saved.filter((x) => x.id !== id);
    },
    testConnection: async (target: ConnTarget): Promise<TestResult> => {
      await delay(700);
      if (target.kind === "alias" && target.alias === "devbox")
        return { ok: true, latencyMs: 38, os: "Linux x86_64 · Ubuntu 24.04.1 LTS", tmuxVersion: "tmux 3.4", claudeVersion: "2.1.3 (Claude Code)", error: null };
      return {
        ok: false,
        latencyMs: null,
        os: null,
        tmuxVersion: null,
        claudeVersion: null,
        error:
          target.kind === "manual" && target.proxyJump
            ? SSH_ERROR
            : `ssh: Could not resolve hostname ${targetName(target)}: nodename nor servname provided, or not known`,
      };
    },
    connect: async (target: ConnTarget, session?: string) => {
      const id = `mock-${seq++}`;
      const name = targetName(target);
      const windows: MockWindow[] =
        view === "confirmKill" || view === "sessionEnded"
          ? [{ id: `@${winSeq++}`, name: "zsh", panes: [newPane()], activePane: 0 }]
          : [
              { id: `@${winSeq++}`, name: "zsh", panes: [newPane()], activePane: 0 },
              { id: `@${winSeq++}`, name: "server", panes: [newPane("tail"), newPane("vim")], activePane: 0 },
            ];
      if (view === "manyWindows" || view === "longNames") {
        const names = ["build", "logs", "claude", "htop", "deploy-staging-eu-west-1-canary", "psql", "notes", "k9s", "tests", "docs", "scratch", "ssh-tunnel", "release-notes-2026.12", "cargo watch"];
        for (const n of names) windows.push({ id: `@${winSeq++}`, name: n, panes: [newPane(n.split(" ")[0])], activePane: 0 });
      }
      const c: MockConn = { id, session: session ?? "main", windows, active: 0, cols: 120, rows: 36 };
      if (c.windows[1]) c.windows[1].panes[1].alternate = true;
      conns.set(id, c);
      setTimeout(() => emitState(id, "connecting"), 0);
      if (view === "connecting" || (view === "multiConn" && name === "devbox" && session === "work")) return id;
      if (view === "error" || (view === "multiConn" && name !== "devbox")) {
        setTimeout(() => {
          conns.delete(id);
          emitState(id, "error", name === "devbox" ? `ssh: connect to host ${name} port 22: Operation timed out` : SSH_ERROR);
        }, 400);
        return id;
      }
      setTimeout(() => {
        if (!conns.has(id)) return;
        emitState(id, "connected");
        emitLayout(c);
        initialScreens(c);
        if (view === "reconnecting") setTimeout(() => emitState(id, "reconnecting", RECONNECT_MESSAGE), 300);
      }, 500);
      return id;
    },
    disconnect: async (connId: string) => {
      conns.delete(connId);
      emitState(connId, "disconnected");
    },
    sendInput: async (connId, paneId, text, bracketed, submit) => {
      const { c, p } = find(connId, paneId);
      const shown = text.replace(/\n/g, "\r\n");
      if (!submit) {
        p.line += text;
        return out(c, p, shown);
      }
      const cmd = p.line + text;
      p.line = "";
      out(c, p, (bracketed ? "\x1b[2m" + shown + "\x1b[0m" : shown) + "\r\n");
      await delay(30);
      prompt(c, p, cmd);
    },
    sendRaw: async (connId, paneId, data) => {
      const { c, p } = find(connId, paneId);
      if (p.alternate) {
        if (data.includes("q") || data === "\x1b") {
          p.alternate = false;
          p.command = "zsh";
          out(c, p, "\x1b[?1049l" + PROMPT);
          emitLayout(c);
        }
        return;
      }
      for (const ch of data) {
        if (ch === "\r") {
          const cmd = p.line;
          p.line = "";
          out(c, p, "\r\n");
          prompt(c, p, cmd);
        } else if (ch === "\x03") {
          p.line = "";
          out(c, p, "^C\r\n" + PROMPT);
        } else if (ch === "\x7f") {
          if (p.line) {
            p.line = p.line.slice(0, -1);
            out(c, p, "\b \b");
          }
        } else if (ch >= " ") {
          p.line += ch;
          out(c, p, ch);
        }
      }
    },
    resize: async (connId, cols, rows) => {
      const c = conns.get(connId);
      if (!c || (c.cols === cols && c.rows === rows)) return;
      c.cols = cols;
      c.rows = rows;
      emitLayout(c);
    },
    tmuxAction: async (connId, action: TmuxAction) => {
      const c = conns.get(connId);
      if (!c) throw new Error(`unknown connection ${connId}`);
      switch (action.type) {
        case "newWindow": {
          const p = newPane();
          c.windows.push({ id: `@${winSeq++}`, name: "zsh", panes: [p], activePane: 0 });
          c.active = c.windows.length - 1;
          emitLayout(c);
          setTimeout(() => restore(c, p, PROMPT, PROMPT_W, 0), 20);
          break;
        }
        case "selectWindow":
          c.active = Math.max(0, c.windows.findIndex((w) => w.id === action.windowId));
          emitLayout(c);
          break;
        case "selectPane":
          for (const [wi, w] of c.windows.entries()) {
            const pi = w.panes.findIndex((p) => p.id === action.paneId);
            if (pi >= 0) {
              w.activePane = pi;
              c.active = wi;
            }
          }
          emitLayout(c);
          break;
        case "killWindow":
          c.windows = c.windows.filter((w) => w.id !== action.windowId);
          c.active = Math.min(c.active, c.windows.length - 1);
          if (c.windows.length === 0) {
            // Like the backend: the session ends, tmux exits and the connection re-attaches
            // into a fresh session.
            emitState(connId, "reconnecting", "tmux exited: server exited");
            setTimeout(() => {
              if (!conns.has(connId)) return;
              const p = newPane();
              c.windows = [{ id: `@${winSeq++}`, name: "zsh", panes: [p], activePane: 0 }];
              c.active = 0;
              emitState(connId, "connected");
              emitLayout(c);
              restore(c, p, PROMPT, PROMPT_W, 0);
            }, 1000);
          } else emitLayout(c);
          break;
        case "renameWindow": {
          const w = c.windows.find((x) => x.id === action.windowId);
          if (w) w.name = action.name;
          emitLayout(c);
          break;
        }
      }
    },
    requestRestore: async (connId, paneId) => {
      const { c, p } = find(connId, paneId);
      restore(c, p, p.alternate ? vimScreen(c) : PROMPT, p.alternate ? 0 : PROMPT_W, 0);
    },
  };

  const events: Events = {
    onOutput: (cb) => on(listeners.output, cb),
    onState: (cb) => on(listeners.state, cb),
    onLayout: (cb) => on(listeners.layout, cb),
    onRestore: (cb) => on(listeners.restore, cb),
  };

  return { api, events };
}

// ---------- ?mockView= scenarios (driven like a user would, through the store and the DOM) ----------

async function waitFor<T>(get: () => T | null | undefined, timeoutMs = 3000): Promise<T> {
  const until = Date.now() + timeoutMs;
  for (;;) {
    const v = get();
    if (v) return v;
    if (Date.now() > until) throw new Error("mock scenario: timed out");
    await delay(25);
  }
}

const buttonByText = (text: string, root: ParentNode = document) =>
  Array.from(root.querySelectorAll("button")).find((b) => b.textContent?.trim() === text && !b.disabled);

async function click(text: string, root?: ParentNode) {
  (await waitFor(() => buttonByText(text, root))).click();
}

function fill(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  el.value = value;
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

function shortcut(key: string, opts: KeyboardEventInit = { metaKey: true }) {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, ...opts }));
}

/** Put the UI into the state named by `?mockView=`. Called once by the store after init. */
export async function runScenario(): Promise<void> {
  const { app } = await import("./stores/app.svelte");
  const view = currentView();
  const host = (name: string) => app.hosts.find((h) => h.name === name);
  const connectTo = async (name: string, session = "main") => {
    const h = host(name);
    if (h) await app.connect(h, session);
  };
  const connected = () => waitFor(() => app.shown?.status === "connected" && app.shown.windows.length > 0, 4000);
  const dialog = () => waitFor(() => document.querySelector<HTMLDialogElement>("dialog[open]"));

  switch (view) {
    case "empty":
    case "noHosts":
      return;
    case "hostDetails":
    case "testOk":
      app.view = { kind: "host", hostId: "ssh:devbox" };
      if (view === "testOk") await click("Test");
      return;
    case "testError":
      app.view = { kind: "host", hostId: "saved-1" };
      await click("Test");
      return;
    case "resolveError":
      app.view = { kind: "host", hostId: "ssh:broken" };
      return;
    case "newConnection":
    case "newConnectionPaste":
    case "newConnectionTest": {
      shortcut("n");
      const d = await dialog();
      if (view === "newConnectionPaste") {
        await click("Paste command", d);
        fill(await waitFor(() => d.querySelector("textarea")), "ssh -X -p 2222 deploy@staging.example.internal uptime");
        await click("Fill form", d);
      } else if (view === "newConnectionTest") {
        const inputs = d.querySelectorAll<HTMLInputElement>("input");
        fill(inputs[1], "staging.example.internal");
        fill(inputs[2], "deploy");
        fill(inputs[4], "bastion");
        await click("Test", d);
      }
      return;
    }
    case "longNames":
      await connectTo(LONG_HOST, LONG_SESSION);
      await connected();
      await connectTo("devbox");
      await connected();
      app.view = { kind: "host", hostId: "saved-2" };
      return;
    case "multiConn":
      await connectTo("devbox");
      await connected();
      await connectTo("staging");
      await connectTo("devbox", "work");
      app.view = { kind: "conn", uid: app.conns[0].uid };
      return;
  }

  if (view === "error") return connectTo("staging");
  await connectTo("devbox");
  if (view === "connecting") return;
  await connected();
  switch (view) {
    case "vim":
      await app.send("vim");
      return;
    case "split":
      app.selectWindowAt(1);
      return;
    case "manyWindows":
      app.selectWindowAt(9);
      return;
    case "closeArmed":
      // The inline confirm disarms after 3 s; arm it late so a screenshot still catches it.
      await delay(2500);
    // falls through
    case "confirmKill":
    case "sessionEnded": {
      const tab = await waitFor(() => document.querySelector(".tab.active"));
      (await waitFor(() => tab.querySelector<HTMLButtonElement>("button"))).click();
      if (view === "sessionEnded") await click("End session", await dialog());
      return;
    }
    case "notice":
      app.flash("tmux: can't find window: @42 (it may have been closed from another client)");
      return;
  }
}
