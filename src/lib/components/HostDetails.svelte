<script lang="ts">
  import { untrack } from "svelte";
  import type {
    HostDetails,
    HostEntry,
    SessionInfo,
    TestResult,
  } from "$lib/api";
  import { api } from "$lib/backend";
  import {
    app,
    DEFAULT_SESSION,
    errText,
    isLive,
    SESSION_RE,
  } from "$lib/stores/app.svelte";
  import TestResultView from "./TestResultView.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import ErrorView from "./ErrorView.svelte";
  import { explainError } from "$lib/errors";

  let { host }: { host: HostEntry } = $props();

  let details = $state<HostDetails | null>(null);
  let detailsError = $state<string | null>(null);
  let testing = $state(false);
  let test = $state<TestResult | null>(null);
  let session = $state(DEFAULT_SESSION);
  let connecting = $state(false);
  let showAllIds = $state(false);

  const sessionValid = $derived(SESSION_RE.test(session));
  const IDS_SHOWN = 2;

  // ---- tmux sessions on the host ----
  let sessions = $state<SessionInfo[] | null>(null);
  let sessionsError = $state<string | null>(null);
  let sessionsLoading = $state(false);
  let sessionsReq = 0;
  let killTarget = $state<SessionInfo | null>(null);
  let killOpen = $state(false);
  let killing = $state<string | null>(null);
  let killError = $state<{ name: string; text: string } | null>(null);
  let now = $state(Date.now() / 1000);
  /** The session listing failed the same way as the Test shown above it. */
  const sameAsTest = $derived.by(() => {
    if (!sessionsError || !test || test.ok) return false;
    if (test.error?.trim() === sessionsError.trim()) return true;
    const a = explainError(test.error).kind;
    return (
      a !== "unknown" && a !== "empty" && a === explainError(sessionsError).kind
    );
  });
  /** Sessions were never requested for this host (it isn't known to work yet). */
  const notLoaded = $derived(
    sessions === null && !sessionsError && !sessionsLoading,
  );

  $effect(() => {
    const t = setInterval(() => (now = Date.now() / 1000), 30_000);
    return () => clearInterval(t);
  });

  $effect(() => {
    const target = host.target;
    let cancelled = false;
    details = null;
    detailsError = null;
    test = null;
    showAllIds = false;
    sessions = null;
    sessionsError = null;
    killError = null;
    // Nothing of the previous host carries over, including answers that are still on their way.
    sessionsReq++;
    sessionsLoading = false;
    testing = false;
    killing = null;
    session = DEFAULT_SESSION;
    api
      .resolveHost(target)
      .then((d) => {
        if (!cancelled) details = d;
      })
      .catch((e) => {
        if (!cancelled) detailsError = errText(e);
      });
    // Only hosts where ssh has worked before get an automatic listing: others may be git-only
    // servers that reject commands (and echo Paneline's script back in a long error).
    untrack(() => {
      if (app.isWorking(host.id)) void loadSessions();
    });
    return () => {
      cancelled = true;
    };
  });

  async function loadSessions() {
    const req = ++sessionsReq;
    const target = host.target;
    const id = host.id;
    sessionsLoading = true;
    now = Date.now() / 1000;
    try {
      const list = await api.listSessions(target);
      app.markWorking(id);
      if (req === sessionsReq) {
        sessions = list;
        sessionsError = null;
      }
    } catch (e) {
      if (req === sessionsReq) {
        sessions = null;
        sessionsError = errText(e);
      }
    } finally {
      if (req === sessionsReq) sessionsLoading = false;
    }
  }

  /** Paneline's live connection to `name` on this host, if any. */
  function ours(name: string) {
    const c = app.connFor(host.target, name);
    return c && isLive(c) ? c : undefined;
  }

  function ago(unix: number): string {
    const d = Math.max(0, now - unix);
    if (d < 45) return "just now";
    if (d < 3600) return `${Math.max(1, Math.round(d / 60))} min ago`;
    if (d < 86400) return `${Math.round(d / 3600)} h ago`;
    if (d < 30 * 86400) return `${Math.round(d / 86400)} d ago`;
    return new Date(unix * 1000).toLocaleDateString(undefined, {
      year: "numeric",
      month: "short",
      day: "numeric",
    });
  }
  const when = (unix: number) => new Date(unix * 1000).toLocaleString();
  const plural = (n: number, word: string) =>
    `${n} ${word}${n === 1 ? "" : "s"}`;

  function askKill(s: SessionInfo) {
    killError = null;
    killTarget = s;
    killOpen = true;
  }

  const killMessage = $derived.by(() => {
    const s = killTarget;
    if (!s) return "";
    const mine = !!ours(s.name);
    const others = s.attached - (mine ? 1 : 0);
    let m = `This ends every program running in it (${plural(s.windows, "window")}): shells, editors, builds, Claude Code. It can’t be undone.`;
    if (mine)
      m += " Paneline is connected to this session: that connection will end.";
    if (others > 0)
      m += ` ${others === 1 ? "Another client is" : `${others} other clients are`} attached and will be detached.`;
    return m;
  });

  async function kill() {
    const s = killTarget;
    if (!s) return;
    const id = host.id;
    killing = s.name;
    killError = null;
    try {
      await api.killSession(host.target, s.name);
    } catch (e) {
      if (host.id === id) killError = { name: s.name, text: errText(e) };
    }
    if (host.id !== id) return;
    killing = null;
    await loadSessions();
  }

  async function runTest() {
    const id = host.id;
    testing = true;
    test = null;
    try {
      const r = await api.testConnection(host.target);
      if (r.ok) app.markWorking(id);
      if (host.id === id) {
        test = r;
        if (r.ok) void loadSessions();
      }
    } catch (e) {
      if (host.id === id)
        test = {
          ok: false,
          latencyMs: null,
          os: null,
          tmuxVersion: null,
          claudeVersion: null,
          codexVersion: null,
          error: errText(e),
        };
    } finally {
      if (host.id === id) testing = false;
    }
  }

  async function open(name: string) {
    if (connecting) return;
    connecting = true;
    try {
      await app.open(host, name);
    } finally {
      connecting = false;
    }
  }

  function connect(e?: SubmitEvent) {
    e?.preventDefault();
    if (sessionValid) void open(session);
  }
</script>

<div class="page">
  <div class="card">
    <header>
      <div>
        <h1>{host.name}</h1>
        <p class="sub">
          {host.source === "sshConfig"
            ? "From ~/.ssh/config"
            : "Saved connection"}
          {#if app.isHidden(host.id)}
            · Hidden from the host list
            <button
              type="button"
              class="more inline"
              onclick={() => app.setHidden(host.id, false)}
            >
              Unhide
            </button>
          {/if}
        </p>
      </div>
    </header>

    {#if detailsError}
      <div class="resolve">
        <div class="resolve-title">
          Couldn’t read this host’s ssh settings (ssh -G)
        </div>
        <pre class="resolve-error">{detailsError}</pre>
      </div>
    {:else}
      <dl class="details" class:loading={!details}>
        <dt>Host</dt>
        <dd>{details?.hostname ?? "…"}</dd>
        <dt>User</dt>
        <dd>{details?.user ?? "…"}</dd>
        <dt>Port</dt>
        <dd>{details?.port ?? "…"}</dd>
        <dt>Identity</dt>
        <dd>
          {#if details}
            {@const ids = details.identityFiles}
            {#if ids.length === 0}
              <span
                class="muted"
                title="No identity file is set or none of the configured files exist: ssh uses keys from ssh-agent and its default key files"
              >
                ssh-agent / defaults
              </span>
            {:else}
              {#each showAllIds ? ids : ids.slice(0, IDS_SHOWN) as f (f)}<div
                  class="id-file"
                  title={f}
                >
                  {f}
                </div>{/each}
              {#if ids.length > IDS_SHOWN}
                <button
                  type="button"
                  class="more"
                  onclick={() => (showAllIds = !showAllIds)}
                >
                  {showAllIds
                    ? "Show fewer"
                    : `+${ids.length - IDS_SHOWN} more`}
                </button>
              {/if}
            {/if}
          {:else}…{/if}
        </dd>
        <dt>Jump host</dt>
        <dd>{details ? (details.proxyJump ?? "—") : "…"}</dd>
      </dl>
    {/if}

    <form class="actions" onsubmit={connect}>
      <label class="session">
        <span>Session</span>
        <input
          class="input mono"
          bind:value={session}
          spellcheck="false"
          autocomplete="off"
          aria-invalid={!sessionValid}
          title="tmux session name: letters, digits, - _ ."
        />
      </label>
      <div class="spacer"></div>
      <button type="button" class="btn" onclick={runTest} disabled={testing}>
        {testing ? "Testing…" : "Test"}
      </button>
      <button
        type="submit"
        class="btn primary"
        disabled={!sessionValid || connecting}
      >
        Connect
      </button>
    </form>
    {#if !sessionValid}
      <p class="field-error">
        Session names may contain letters, digits, “-”, “_” and “.”.
      </p>
    {/if}

    {#if testing}
      <p class="testing">
        <span class="spinner" aria-hidden="true"></span>Running an ssh round
        trip…
      </p>
    {:else if test}
      <TestResultView result={test} target={host.target} hostId={host.id} />
    {/if}

    <section class="sessions" aria-labelledby="sessions-title">
      <div class="sec-head">
        <h2 id="sessions-title">Sessions</h2>
        {#if sessions?.length}<span class="count">{sessions.length}</span>{/if}
        <div class="spacer"></div>
        {#if !notLoaded}
          <button
            type="button"
            class="refresh"
            onclick={loadSessions}
            disabled={sessionsLoading}
            title="List the tmux sessions on this host again"
          >
            {#if sessionsLoading}<span class="spinner sm" aria-hidden="true"
              ></span>{/if}
            {sessionsLoading ? "Loading…" : "Refresh"}
          </button>
        {/if}
      </div>

      {#if sameAsTest}
        <p class="sess-empty">
          Couldn’t list sessions: ssh failed with the error above.
        </p>
      {:else if sessionsError}
        <ErrorView
          title="Couldn’t list sessions"
          text={sessionsError}
          target={host.target}
          hostId={host.id}
        />
      {:else if notLoaded}
        <div
          class="sess-empty not-loaded"
          title="Sessions are listed automatically once ssh has worked for this host"
        >
          <span>Not loaded yet</span>
          <button type="button" class="btn sm" onclick={loadSessions}>
            Load sessions
          </button>
        </div>
      {:else if sessions === null}
        <p class="testing">
          <span class="spinner" aria-hidden="true"></span>Listing tmux sessions…
        </p>
      {:else if sessions.length === 0}
        <p class="sess-empty">
          No tmux sessions on this host. Connect starts “{sessionValid
            ? session
            : DEFAULT_SESSION}”.
        </p>
      {:else}
        <ul class="sess-list" class:stale={sessionsLoading}>
          {#each sessions as s (s.name)}
            {@const mine = ours(s.name)}
            <li class="sess" class:mine>
              <div class="sess-info">
                <div class="sess-line">
                  <span class="sess-name mono" title={s.name}>{s.name}</span>
                  {#if mine}<span
                      class="tag pl"
                      title="Paneline is connected to this session"
                    >
                      Paneline
                    </span>{/if}
                  {#if s.attached > 0}
                    <span
                      class="tag att"
                      title={`${plural(s.attached, "client")} attached${mine ? " (incl. Paneline)" : ""}`}
                    >
                      attached{s.attached > 1 ? ` · ${s.attached}` : ""}
                    </span>
                  {/if}
                </div>
                <div class="sess-meta">
                  {plural(s.windows, "window")} ·
                  <span title={`Created ${when(s.created)}`}>
                    created {ago(s.created)}
                  </span>
                  ·
                  <span title={`Last activity ${when(s.activity)}`}>
                    active {ago(s.activity)}
                  </span>
                </div>
              </div>
              <button
                type="button"
                class="btn sm"
                title={mine
                  ? "Show Paneline’s connection to this session"
                  : `Connect to “${s.name}”`}
                disabled={connecting}
                onclick={() => open(s.name)}
              >
                {mine ? "Show" : "Attach"}
              </button>
              <button
                type="button"
                class="btn sm kill"
                title="Kill this session and every program in it"
                disabled={killing !== null}
                onclick={() => askKill(s)}
              >
                {killing === s.name ? "Killing…" : "Kill"}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      {#if killError}
        <ErrorView
          title={`Couldn’t kill “${killError.name}”`}
          text={killError.text}
          target={host.target}
        />
      {/if}
    </section>
  </div>
</div>

<ConfirmDialog
  bind:open={killOpen}
  title={`Kill session “${killTarget?.name ?? ""}”?`}
  message={killMessage}
  confirmLabel="Kill session"
  destructive
  onconfirm={kill}
/>

<style>
  .page {
    flex: 1;
    overflow: auto;
    display: flex;
    justify-content: center;
    padding: 48px 32px;
  }
  .card {
    width: 100%;
    max-width: 520px;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  h1 {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
    line-height: 1.3;
    letter-spacing: -0.015em;
    overflow-wrap: anywhere;
  }
  .sub {
    margin: 4px 0 0;
    color: var(--text-3);
    font-size: 12px;
  }
  .details {
    display: grid;
    grid-template-columns: 88px 1fr;
    gap: 8px 12px;
    margin: 0;
    padding: 14px 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-size: 13px;
  }
  .details.loading dd {
    color: var(--text-3);
  }
  dt {
    color: var(--text-3);
  }
  dd {
    margin: 0;
    font-family: var(--mono);
    font-size: 12px;
    line-height: 18px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .resolve-title {
    margin-bottom: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--red);
  }
  .resolve-error {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--red) 22%, var(--border));
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--red) 4%, var(--surface));
    color: var(--text-1);
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 220px;
    overflow: auto;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .session {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--text-2);
  }
  .session input {
    width: 140px;
  }
  .spacer {
    flex: 1;
  }
  .field-error {
    margin: -12px 0 0 62px;
    color: var(--red);
    font-size: 12px;
  }
  .testing {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    color: var(--text-3);
    font-size: 13px;
  }
  .muted {
    color: var(--text-3);
    font-family: var(--font);
    font-size: 12.5px;
  }
  .id-file {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .more {
    margin-top: 2px;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font-family: var(--font);
    font-size: 12px;
    cursor: default;
  }
  .more.inline {
    margin: 0 0 0 4px;
    line-height: inherit;
    vertical-align: baseline;
  }
  .more:hover {
    text-decoration: underline;
  }
  .sessions {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .sec-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 24px;
  }
  h2 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }
  .count {
    padding: 0 6px;
    border-radius: 9px;
    background: var(--grey-150);
    color: var(--text-2);
    font-size: 11px;
    line-height: 17px;
  }
  .refresh {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--accent);
    font-size: 12px;
    font-weight: 500;
    cursor: default;
  }
  .refresh:hover:not(:disabled) {
    background: var(--accent-soft);
  }
  .refresh:disabled {
    color: var(--text-3);
  }
  .refresh:focus-visible {
    outline: 2px solid var(--focus-ring);
  }
  .sess-empty {
    margin: 0;
    padding: 14px 16px;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    color: var(--text-3);
    font-size: 13px;
  }
  .not-loaded {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-top: 9px;
    padding-bottom: 9px;
  }
  .sess-list {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    transition: opacity 120ms ease;
  }
  .sess-list.stale {
    opacity: 0.6;
  }
  .sess {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 10px 9px 14px;
  }
  .sess + .sess {
    border-top: 1px solid var(--border);
  }
  .sess.mine {
    background: color-mix(in srgb, var(--accent) 4%, var(--surface));
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .sess-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sess-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .sess-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
    font-weight: 600;
  }
  .tag {
    flex: none;
    padding: 0 6px;
    border: 1px solid;
    border-radius: 4px;
    font-size: 10.5px;
    font-weight: 500;
    line-height: 15px;
  }
  .tag.pl {
    border-color: color-mix(in srgb, var(--accent) 40%, var(--border));
    background: var(--accent-soft);
    color: var(--accent-strong);
  }
  .tag.att {
    border-color: color-mix(in srgb, var(--green) 40%, var(--border));
    background: color-mix(in srgb, var(--green) 9%, var(--surface));
    color: var(--green-text);
  }
  .sess-meta {
    color: var(--text-3);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .btn.sm {
    flex: none;
    height: 24px;
    padding: 0 10px;
    font-size: 12px;
  }
  .btn.kill {
    color: var(--red);
  }
  .btn.kill:hover:not(:disabled) {
    border-color: color-mix(in srgb, var(--red) 45%, var(--border-strong));
    background: color-mix(in srgb, var(--red) 6%, var(--surface));
  }
  .spinner.sm {
    width: 10px;
    height: 10px;
  }
  .spinner {
    flex: none;
    width: 12px;
    height: 12px;
    border: 1.5px solid var(--grey-200);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
