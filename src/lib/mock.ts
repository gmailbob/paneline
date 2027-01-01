// Browser-only mock backend for `npm run dev` outside Tauri. Never loaded inside the app
// (see backend.ts). It imitates the Rust side closely enough to exercise every UI path:
// two hosts, a session with two windows (one split, one pane on the alternate screen),
// echoing input, a failing Test, window actions and resizes, and a tmux session list per host
// (list / attach / kill).
//
// `?mockView=<name>` (see MOCK_VIEWS / runScenario below) puts the UI into one specific state so
// every screen can be screenshotted with headless Chrome, which can't click.
import type {
  ConnStatus,
  ConnTarget,
  HostDetails,
  HostEntry,
  BufferEvent,
  LayoutEvent,
  OpenState,
  OutputEvent,
  PaneInfo,
  RestoreEvent,
  SavedConnection,
  SessionInfo,
  Settings,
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
  /** Everything on its normal screen, replayed by `requestRestore`. */
  log: string;
}
interface MockWindow {
  id: string;
  name: string;
  panes: MockPane[];
  activePane: number;
}
interface MockConn {
  id: string;
  host: string;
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
  "sessions",
  "sessionsEmpty",
  "sessionsError",
  "sessionsKill",
  "raw",
  "rawOff",
  "hiddenGroup",
  "hostMenu",
  "gitHost",
  "gitHostDetails",
  "gitConnect",
  "notLoaded",
  "appearance",
  "themeDark",
  "sidebarHidden",
  "editor",
] as const;
export type MockView = (typeof MOCK_VIEWS)[number];

function currentView(): MockView {
  const v =
    typeof location === "undefined"
      ? null
      : new URLSearchParams(location.search).get("mockView");
  return (MOCK_VIEWS as readonly string[]).includes(v ?? "")
    ? (v as MockView)
    : "default";
}

const LONG_HOST =
  "build-runner-eu-west-1-c5-9xlarge-0042.ci.example-corporation.internal";
const LONG_SAVED =
  "Analytics warehouse — primary (eu-central-1, read-only replica)";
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
const SESSIONS_ERROR = [
  "Warning: Permanently added 'devbox.corp.example.com' (ED25519) to the list of known hosts.",
  "error connecting to /tmp/tmux-1000/default (Permission denied)",
].join("\n");
// A git-only server (gitolite / GitHub Enterprise style) that rejects every command and echoes
// Paneline's remote script back. Built like the real scripts (protocol.rs, probe.rs).
const GIT_HOST = "git.example.com";
const GIT_HIDDEN = "github.example.com";
const PREAMBLE =
  'PATH="$HOME/.local/bin:$PATH"; v=$(tmux -V 2>/dev/null) || { echo "Paneline: tmux is not installed on this host." >&2; exit 97; }; ' +
  'case "$v" in "tmux 0."*|"tmux 1."*|"tmux 2."*|"tmux 3.0"*) echo "Paneline: $v on this host is too old. Paneline needs tmux 3.1 or newer (tested with 3.6a)." >&2; exit 98;; esac; ' +
  '[ -n "$LC_ALL$LC_CTYPE$LANG" ] || export LANG=C.UTF-8; ';
const LIST_SCRIPT =
  `sh -c '${PREAMBLE}out=$(tmux -u list-sessions -F "#{session_name}\x1f#{session_windows}\x1f#{session_attached}\x1f#{session_created}\x1f#{session_activity}" 2>&1) && printf "%s\\n" "$out" || ` +
  `case "$out" in *"no server running"*|*"error connecting"*) echo PL_NO_SERVER;; *) echo "$out" >&2; exit 1;; esac'`;
const ATTACH_SCRIPT = `sh -c '${PREAMBLE}exec tmux -u -C new-session -A -s paneline'`;
const TEST_SCRIPT =
  'sh -c \'echo PL_OK; echo "PL_OS=$(uname -sm 2>/dev/null)"; if [ -r /etc/os-release ]; then v=$(sed -n "s/^PRETTY_NAME=//p" /etc/os-release 2>/dev/null | head -n 1); ' +
  '[ -n "$v" ] && echo "PL_PRETTY=$v"; fi; v=$(tmux -V 2>/dev/null) && [ -n "$v" ] && echo "PL_TMUX=$v"; exit 0\'';
const gitRefusal = (script: string) =>
  `Invalid user (bob) attempting to run '${script}' instead of a permitted command`;
const RECONNECT_MESSAGE =
  "Connection to devbox.corp.example.com closed by remote host.\nclient_loop: send disconnect: Broken pipe";

export function createMockBackend(): { api: Api; events: Events } {
  const listeners = {
    output: new Set<Listener<OutputEvent>>(),
    state: new Set<Listener<StateEvent>>(),
    buffer: new Set<Listener<BufferEvent>>(),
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
  const alias = (name: string): HostEntry => ({
    id: `ssh:${name}`,
    name,
    source: "sshConfig",
    target: { kind: "alias", alias: name },
  });
  const gitHosts = [alias(GIT_HOST), alias(GIT_HIDDEN)];
  const sshConfigHosts: HostEntry[] =
    view === "noHosts"
      ? []
      : view === "longNames"
        ? [alias("devbox"), alias(LONG_HOST), alias("gpu-box"), ...gitHosts]
        : view === "resolveError"
          ? [alias("devbox"), alias("broken"), ...gitHosts]
          : [alias("devbox"), ...gitHosts];
  // Per-Mac settings (settings.json): one git host hidden, only devbox known to work.
  // `?mockTheme=<id>` starts with a saved terminal theme (any string, to try unknown ids too).
  const savedTheme =
    typeof location === "undefined"
      ? null
      : new URLSearchParams(location.search).get("mockTheme");
  const keepOpen =
    typeof location !== "undefined" &&
    new URLSearchParams(location.search).has("mockOpen");
  let settings: Settings = {
    hiddenHosts: [`ssh:${GIT_HIDDEN}`],
    mutedHosts: [],
    workingHosts: ["ssh:devbox"],
    terminalTheme: savedTheme,
    terminalFont: null,
    terminalFontSize: null,
    dark: false,
    sidebarHidden: view === "sidebarHidden",
  };
  const copySettings = (): Settings => ({
    ...settings,
    hiddenHosts: [...settings.hiddenHosts],
    mutedHosts: [...settings.mutedHosts],
    workingHosts: [...settings.workingHosts],
  });
  const isGit = (t: ConnTarget) =>
    t.kind === "alias" && (t.alias === GIT_HOST || t.alias === GIT_HIDDEN);
  let saved: SavedConnection[] =
    view === "noHosts"
      ? []
      : [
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
                    identityFile:
                      "~/.ssh/keys/analytics/warehouse-readonly-2026-rotation.ed25519",
                    proxyJump:
                      "jump-user@bastion-a.eu-central-1.example-corporation.internal:2222",
                    options: [],
                  },
                } satisfies SavedConnection,
              ]
            : []),
        ];
  const conns = new Map<string, MockConn>();
  // tmux sessions per host name; `others` = clients attached from outside Paneline.
  type MockSession = {
    name: string;
    windows: number;
    others: number;
    created: number;
    activity: number;
  };
  const t0 = Math.floor(Date.now() / 1000);
  const hostSessions = new Map<string, MockSession[]>([
    [
      "devbox",
      view === "sessionsEmpty"
        ? []
        : [
            {
              name: "paneline",
              windows: 2,
              others: 0,
              created: t0 - 3 * 86400 - 3600,
              activity: t0 - 2 * 60,
            },
            {
              name: "work",
              windows: 4,
              others: 1,
              created: t0 - 9 * 86400,
              activity: t0 - 3 * 3600,
            },
            {
              name: "claude-refactor",
              windows: 1,
              others: 0,
              created: t0 - 26 * 3600,
              activity: t0 - 50 * 60,
            },
          ],
    ],
  ]);
  let seq = 1;
  let paneSeq = 1;
  let winSeq = 1;

  const newPane = (command = "zsh"): MockPane => ({
    id: `%${paneSeq++}`,
    title: "bob@devbox",
    command,
    alternate: false,
    line: "",
    log: "",
  });

  function paneSizes(
    c: MockConn,
    w: MockWindow,
  ): { width: number; height: number }[] {
    if (w.panes.length === 1) return [{ width: c.cols, height: c.rows }];
    const left = Math.floor((c.cols - 1) / 2);
    return w.panes.map((_, i) => ({
      width: i === 0 ? left : c.cols - left - 1,
      height: c.rows,
    }));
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
      return {
        id: w.id,
        index: wi,
        name: w.name,
        active: wi === c.active,
        panes,
      };
    });
    const e: LayoutEvent = { connId: c.id, sessionName: c.session, windows };
    listeners.layout.forEach((cb) => cb(e));
  }
  function emitState(
    connId: string,
    status: ConnStatus,
    message: string | null = null,
  ) {
    listeners.state.forEach((cb) => cb({ connId, status, message }));
  }
  function out(c: MockConn, p: MockPane, s: string) {
    if (s.startsWith("\x1b[H\x1b[2J")) p.log = "";
    if (!p.alternate) p.log += s;
    const e: OutputEvent = { connId: c.id, paneId: p.id, dataB64: b64(s) };
    listeners.output.forEach((cb) => cb(e));
  }
  function restore(
    c: MockConn,
    p: MockPane,
    data: string,
    cursorX: number,
    cursorY: number,
  ) {
    if (!p.alternate) p.log = data;
    const e: RestoreEvent = {
      connId: c.id,
      paneId: p.id,
      dataB64: b64(data),
      cursorX,
      cursorY,
      alternate: p.alternate,
    };
    listeners.restore.forEach((cb) => cb(e));
  }

  function vimScreen(c: MockConn): string {
    const lines = [
      "\x1b[1mfn\x1b[0m \x1b[34mmain\x1b[0m() {",
      '    \x1b[35mprintln!\x1b[0m(\x1b[32m"hello from paneline"\x1b[0m);',
      "}",
    ];
    const rows: string[] = [];
    for (let i = 0; i < c.rows - 1; i++)
      rows.push(lines[i] ?? "\x1b[34m~\x1b[0m");
    rows.push(
      `\x1b[7m src/main.rs                                   1,1  All \x1b[0m`,
    );
    return rows.join("\r\n");
  }

  function codexScreen(c: MockConn): string {
    const rows = Array.from({ length: c.rows - 1 }, (_, i) => `line ${i}`);
    return rows.join("\r\n") + "\x1b[?1002h\x1b[?1006h";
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
    if (t === "codex") {
      // Like Codex: its own screen, and it asks for the mouse.
      p.alternate = true;
      p.command = t;
      out(c, p, "\x1b[?1049h\x1b[H\x1b[2J" + codexScreen(c));
      emitLayout(c);
      return;
    }
    if (t === "copy")
      // Like a program that copies with `tmux load-buffer`.
      listeners.buffer.forEach((cb) => cb({ connId: c.id, name: "buffer7" }));
    if (t === "clear") return out(c, p, "\x1b[H\x1b[2J" + PROMPT);
    if (t === "ls") return out(c, p, lsOutput() + "\r\n" + PROMPT);
    if (t === "") return out(c, p, PROMPT);
    out(
      c,
      p,
      `\x1b[2mmock: ran ${JSON.stringify(t.length > 60 ? t.slice(0, 60) + "…" : t)}\x1b[0m\r\n` +
        PROMPT,
    );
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
  const connsOf = (host: string, session: string) =>
    [...conns.values()].filter((c) => c.host === host && c.session === session);

  const api: Api = {
    listHosts: async () => ({
      hosts: [
        ...sshConfigHosts,
        ...saved.map((s): HostEntry => ({
          id: s.id,
          name: s.name,
          source: "saved",
          target: s.target,
        })),
      ],
      error: null,
    }),
    resolveHost: async (target: ConnTarget): Promise<HostDetails> => {
      await delay(120);
      if (target.kind === "alias" && target.alias === "broken")
        throw RESOLVE_ERROR;
      if (isGit(target) && target.kind === "alias")
        return {
          hostname: target.alias,
          user: "git",
          port: 22,
          identityFiles: ["~/.ssh/id_ed25519"],
          proxyJump: null,
        };
      if (target.kind === "alias")
        // No IdentityFile in the config and no default key file on disk: ssh-agent only.
        return {
          hostname: "devbox.corp.example.com",
          user: "bob",
          port: 22,
          identityFiles: [],
          proxyJump: null,
        };
      return {
        hostname: target.host,
        user: target.user ?? "bob",
        port: target.port ?? 22,
        identityFiles: target.identityFile
          ? target.port === 5022
            ? [
                target.identityFile,
                "~/.ssh/id_ed25519",
                "~/.ssh/id_rsa",
                "~/.ssh/id_ecdsa",
              ]
            : [target.identityFile, "~/.ssh/id_rsa"]
          : ["~/.ssh/id_ed25519"],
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
      if (!user && !port && !identityFile && !proxyJump && host === "devbox")
        return { kind: "alias", alias: host };
      return {
        kind: "manual",
        host,
        user,
        port,
        identityFile,
        proxyJump,
        options: [],
      };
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
      if (isGit(target))
        return {
          ok: false,
          latencyMs: null,
          os: null,
          tmuxVersion: null,
          claudeVersion: null,
          codexVersion: null,
          error: gitRefusal(TEST_SCRIPT),
        };
      if (target.kind === "alias" && target.alias === "devbox")
        return {
          ok: true,
          latencyMs: 38,
          os: "Linux x86_64 · Ubuntu 24.04.1 LTS",
          tmuxVersion: "tmux 3.4",
          claudeVersion: "2.1.3",
          codexVersion: "0.46.0",
          error: null,
        };
      return {
        ok: false,
        latencyMs: null,
        os: null,
        tmuxVersion: null,
        claudeVersion: null,
        codexVersion: null,
        error:
          target.kind === "manual" && target.proxyJump
            ? SSH_ERROR
            : `ssh: Could not resolve hostname ${targetName(target)}: nodename nor servname provided, or not known`,
      };
    },
    listSessions: async (target: ConnTarget): Promise<SessionInfo[]> => {
      await delay(350);
      const name = targetName(target);
      if (view === "sessionsError" && name === "devbox") throw SESSIONS_ERROR;
      if (target.kind === "manual" && target.proxyJump) throw SSH_ERROR;
      if (name === "broken") throw RESOLVE_ERROR;
      if (isGit(target)) throw gitRefusal(LIST_SCRIPT);
      return (hostSessions.get(name) ?? []).map((x) => {
        const live = connsOf(name, x.name);
        return {
          name: x.name,
          windows: live[0]?.windows.length ?? x.windows,
          attached: x.others + live.length,
          created: x.created,
          activity: live.length
            ? Math.floor(Date.now() / 1000) - 5
            : x.activity,
        };
      });
    },
    getSettings: async () => copySettings(),
    setHostMuted: async (id: string, muted: boolean) => {
      await delay(40);
      const rest = settings.mutedHosts.filter((x) => x !== id);
      settings = { ...settings, mutedHosts: muted ? [...rest, id] : rest };
      return copySettings();
    },
    setHostHidden: async (id: string, hidden: boolean) => {
      await delay(40);
      const rest = settings.hiddenHosts.filter((x) => x !== id);
      settings = { ...settings, hiddenHosts: hidden ? [...rest, id] : rest };
      return copySettings();
    },
    markHostWorking: async (id: string) => {
      await delay(40);
      if (!settings.workingHosts.includes(id))
        settings = {
          ...settings,
          workingHosts: [...settings.workingHosts, id],
        };
      return copySettings();
    },
    setTerminalTheme: async (id: string | null) => {
      await delay(40);
      // Same rule as the backend: a lowercase slug or null.
      if (id !== null && !/^[a-z0-9-]{1,40}$/.test(id))
        throw `invalid terminal theme id: ${JSON.stringify(id)}`;
      settings = { ...settings, terminalTheme: id };
      return copySettings();
    },
    setAppearance: async (dark: boolean) => {
      settings = { ...settings, dark };
    },
    setSidebarHidden: async (hidden: boolean) => {
      await delay(40);
      settings = { ...settings, sidebarHidden: hidden };
      return copySettings();
    },
    setTrayStatus: async () => {},
    notify: async (title: string, body: string) => {
      console.info(`[notify] ${title}: ${body}`);
    },
    setAttentionCount: async () => {},
    setTerminalFont: async (font: string | null, size: number | null) => {
      await delay(40);
      if (font !== null && !/^[a-z0-9-]{1,40}$/.test(font))
        throw `invalid terminal font id: ${JSON.stringify(font)}`;
      if (
        size !== null &&
        !(Number.isInteger(size) && size >= 10 && size <= 20)
      )
        throw `font size ${size} out of range`;
      settings = { ...settings, terminalFont: font, terminalFontSize: size };
      return copySettings();
    },
    killSession: async (target: ConnTarget, session: string) => {
      await delay(250);
      const name = targetName(target);
      const list = hostSessions.get(name) ?? [];
      if (!list.some((x) => x.name === session))
        throw `can't find session: ${session}`;
      hostSessions.set(
        name,
        list.filter((x) => x.name !== session),
      );
      // Like the backend: tmux sends a bare %exit to attached clients, which ends in "disconnected".
      for (const c of connsOf(name, session)) {
        conns.delete(c.id);
        emitState(c.id, "disconnected", "tmux exited: session killed");
      }
    },
    // `?mockOpen`: what is open survives a reload of the page.
    loadOpen: async (): Promise<OpenState> =>
      JSON.parse(
        (keepOpen && localStorage.getItem("mockOpen")) ||
          '{"conns":[],"shown":null}',
      ),
    saveOpen: async (open) => {
      if (keepOpen) localStorage.setItem("mockOpen", JSON.stringify(open));
    },
    readBuffer: async (_connId, name) => `text of ${name}`,
    writeClipboard: async (text) => {
      console.info(`[clipboard] ${text}`);
    },
    openUrl: async (url) => {
      console.info(`[open] ${url}`);
    },
    connect: async (target: ConnTarget, session: string, create: boolean) => {
      const id = `mock-${seq++}`;
      const name = targetName(target);
      const windows: MockWindow[] =
        view === "confirmKill" || view === "sessionEnded"
          ? [
              {
                id: `@${winSeq++}`,
                name: "zsh",
                panes: [newPane()],
                activePane: 0,
              },
            ]
          : [
              {
                id: `@${winSeq++}`,
                name: "zsh",
                panes: [newPane()],
                activePane: 0,
              },
              {
                id: `@${winSeq++}`,
                name: "server",
                panes: [newPane("tail"), newPane("vim")],
                activePane: 0,
              },
            ];
      if (view === "manyWindows" || view === "longNames") {
        const names = [
          "build",
          "logs",
          "claude",
          "htop",
          "deploy-staging-eu-west-1-canary",
          "psql",
          "notes",
          "k9s",
          "tests",
          "docs",
          "scratch",
          "ssh-tunnel",
          "release-notes-2026.12",
          "cargo watch",
        ];
        for (const n of names)
          windows.push({
            id: `@${winSeq++}`,
            name: n,
            panes: [newPane(n.split(" ")[0])],
            activePane: 0,
          });
      }
      const c: MockConn = {
        id,
        host: name,
        session: session ?? "paneline",
        windows,
        active: 0,
        cols: 120,
        rows: 36,
      };
      const list = hostSessions.get(name) ?? [];
      if (!list.some((x) => x.name === c.session)) {
        const now = Math.floor(Date.now() / 1000);
        list.push({
          name: c.session,
          windows: windows.length,
          others: 0,
          created: now,
          activity: now,
        });
      }
      hostSessions.set(name, list);
      if (c.windows[1]) c.windows[1].panes[1].alternate = true;
      conns.set(id, c);
      if (!create && c.session === "gone") {
        setTimeout(() => {
          conns.delete(id);
          emitState(
            id,
            "error",
            "Paneline: that session is no longer running on this host.",
          );
        }, 200);
        return id;
      }
      setTimeout(() => emitState(id, "connecting"), 0);
      if (
        view === "connecting" ||
        (view === "multiConn" && name === "devbox" && session === "work")
      )
        return id;
      if (isGit(target)) {
        setTimeout(() => {
          conns.delete(id);
          emitState(id, "error", gitRefusal(ATTACH_SCRIPT));
        }, 400);
        return id;
      }
      if (view === "error" || (view === "multiConn" && name !== "devbox")) {
        setTimeout(() => {
          conns.delete(id);
          emitState(
            id,
            "error",
            name === "devbox"
              ? `ssh: connect to host ${name} port 22: Operation timed out`
              : SSH_ERROR,
          );
        }, 400);
        return id;
      }
      setTimeout(() => {
        if (!conns.has(id)) return;
        emitState(id, "connected");
        emitLayout(c);
        initialScreens(c);
        if (view === "reconnecting")
          setTimeout(
            () => emitState(id, "reconnecting", RECONNECT_MESSAGE),
            300,
          );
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
          c.windows.push({
            id: `@${winSeq++}`,
            name: "zsh",
            panes: [p],
            activePane: 0,
          });
          c.active = c.windows.length - 1;
          emitLayout(c);
          setTimeout(() => restore(c, p, PROMPT, PROMPT_W, 0), 20);
          break;
        }
        case "selectWindow":
          c.active = Math.max(
            0,
            c.windows.findIndex((w) => w.id === action.windowId),
          );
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
            // Like the backend: the session ends, and the connection with it.
            conns.delete(connId);
            emitState(
              connId,
              "disconnected",
              "the tmux session ended (closed or killed on the server) or was detached elsewhere",
            );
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
      if (p.alternate)
        return restore(
          c,
          p,
          "\x1b[?1049h\x1b[H" +
            (p.command === "codex" ? codexScreen(c) : vimScreen(c)),
          0,
          0,
        );
      const lines = p.log.split("\r\n");
      const last = lines[lines.length - 1].replace(/\x1b\[[0-9;]*m/g, "");
      restore(
        c,
        p,
        p.log,
        Math.min(last.length, c.cols - 1),
        Math.min(lines.length, c.rows) - 1,
      );
    },
  };

  const events: Events = {
    onOutput: (cb) => on(listeners.output, cb),
    onState: (cb) => on(listeners.state, cb),
    onLayout: (cb) => on(listeners.layout, cb),
    onRestore: (cb) => on(listeners.restore, cb),
    onBuffer: (cb) => on(listeners.buffer, cb),
  };

  return { api, events };
}

// ---------- ?mockView= scenarios (driven like a user would, through the store and the DOM) ----------

async function waitFor<T>(
  get: () => T | null | undefined,
  timeoutMs = 3000,
): Promise<T> {
  const until = Date.now() + timeoutMs;
  for (;;) {
    const v = get();
    if (v) return v;
    if (Date.now() > until) throw new Error("mock scenario: timed out");
    await delay(25);
  }
}

const buttonByText = (text: string, root: ParentNode = document) =>
  Array.from(root.querySelectorAll("button")).find(
    (b) => b.textContent?.trim() === text && !b.disabled,
  );

async function click(text: string, root?: ParentNode) {
  (await waitFor(() => buttonByText(text, root))).click();
}

function fill(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  el.value = value;
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

function shortcut(key: string, opts: KeyboardEventInit = { metaKey: true }) {
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key, bubbles: true, ...opts }),
  );
}

/** Put the UI into the state named by `?mockView=`. Called once by the store after init. */
export async function runScenario(): Promise<void> {
  const { app } = await import("./stores/app.svelte");
  const view = currentView();
  const host = (name: string) => app.hosts.find((h) => h.name === name);
  const connectTo = async (name: string, session = "paneline") => {
    const h = host(name);
    if (h) await app.connect(h, session);
  };
  const connected = () =>
    waitFor(
      () => app.shown?.status === "connected" && app.shown.windows.length > 0,
      4000,
    );
  const dialog = () =>
    waitFor(() => document.querySelector<HTMLDialogElement>("dialog[open]"));

  switch (view) {
    case "empty":
    case "noHosts":
      return;
    case "hostDetails":
    case "testOk":
      app.view = { kind: "host", hostId: "ssh:devbox" };
      if (view === "testOk") await click("Test");
      return;
    case "sessions":
    case "sessionsKill":
      await connectTo("devbox");
      await connected();
      app.view = { kind: "host", hostId: "ssh:devbox" };
      if (view === "sessionsKill") {
        const row = await waitFor(() =>
          Array.from(document.querySelectorAll(".sess")).find(
            (r) => r.querySelector(".sess-name")?.textContent === "paneline",
          ),
        );
        await click("Kill", row);
      }
      return;
    case "sessionsEmpty":
    case "sessionsError":
      app.view = { kind: "host", hostId: "ssh:devbox" };
      return;
    case "hiddenGroup":
      app.hiddenOpen = true;
      app.view = { kind: "host", hostId: `ssh:${GIT_HIDDEN}` };
      return;
    case "hostMenu": {
      app.view = { kind: "host", hostId: "saved-1" };
      const row = await waitFor(() =>
        Array.from(
          document.querySelectorAll<HTMLElement>(".sidebar .item"),
        ).find((r) => r.textContent?.includes("staging")),
      );
      await delay(400);
      const r = row.getBoundingClientRect();
      row.dispatchEvent(
        new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
          clientX: r.left + 60,
          clientY: r.top + r.height / 2,
        }),
      );
      return;
    }
    case "gitHost":
    case "gitHostDetails": {
      app.view = { kind: "host", hostId: `ssh:${GIT_HOST}` };
      await click("Load sessions");
      if (view === "gitHostDetails")
        (
          await waitFor(() =>
            document.querySelector<HTMLDetailsElement>(".sessions details"),
          )
        ).open = true;
      return;
    }
    case "gitConnect":
      return connectTo(GIT_HOST);
    case "notLoaded":
      app.view = { kind: "host", hostId: "saved-1" };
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
        fill(
          await waitFor(() => d.querySelector("textarea")),
          "ssh -X -p 2222 deploy@staging.example.internal uptime",
        );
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
      (
        await waitFor(() => tab.querySelector<HTMLButtonElement>("button"))
      ).click();
      if (view === "sessionEnded") await click("End session", await dialog());
      return;
    }
    case "raw":
    case "rawOff":
      app.toggleRaw();
      if (view === "rawOff") {
        // Back to the input line: it reappears and takes focus.
        await delay(300);
        app.toggleRaw();
      }
      return;
    case "appearance":
      (
        await waitFor(() =>
          document.querySelector<HTMLButtonElement>(
            '.sidebar button[aria-label="Appearance"]',
          ),
        )
      ).click();
      return;
    case "themeDark":
      // Live switch of an already rendered session (as from the picker).
      await delay(200);
      await app.setTerminalTheme("one-dark");
      return;
    case "editor":
      app.setDraft(
        app.shown!,
        "Please refactor the reconnect logic:\n\n1. keep the last size\n2. redraw every pane\n3. add a test",
      );
      app.openEditor();
      return;
    case "notice":
      app.flash(
        "tmux: can't find window: @42 (it may have been closed from another client)",
      );
      return;
  }
}
