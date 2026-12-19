<script lang="ts">
  import type { HostDetails, HostEntry, TestResult } from "$lib/api";
  import { api } from "$lib/backend";
  import { app, errText, SESSION_RE } from "$lib/stores/app.svelte";
  import TestResultView from "./TestResultView.svelte";

  let { host }: { host: HostEntry } = $props();

  let details = $state<HostDetails | null>(null);
  let detailsError = $state<string | null>(null);
  let testing = $state(false);
  let test = $state<TestResult | null>(null);
  let session = $state("main");
  let connecting = $state(false);

  const sessionValid = $derived(SESSION_RE.test(session));

  $effect(() => {
    const target = host.target;
    let cancelled = false;
    details = null;
    detailsError = null;
    test = null;
    api
      .resolveHost(target)
      .then((d) => {
        if (!cancelled) details = d;
      })
      .catch((e) => {
        if (!cancelled) detailsError = errText(e);
      });
    return () => {
      cancelled = true;
    };
  });

  async function runTest() {
    const id = host.id;
    testing = true;
    test = null;
    try {
      const r = await api.testConnection(host.target);
      if (host.id === id) test = r;
    } catch (e) {
      if (host.id === id)
        test = { ok: false, latencyMs: null, os: null, tmuxVersion: null, claudeVersion: null, error: errText(e) };
    } finally {
      testing = false;
    }
  }

  async function connect(e?: SubmitEvent) {
    e?.preventDefault();
    if (!sessionValid || connecting) return;
    connecting = true;
    try {
      await app.connect(host, session);
    } finally {
      connecting = false;
    }
  }
</script>

<div class="page">
  <div class="card">
    <header>
      <div>
        <h1>{host.name}</h1>
        <p class="sub">{host.source === "sshConfig" ? "From ~/.ssh/config" : "Saved connection"}</p>
      </div>
    </header>

    {#if detailsError}
      <pre class="resolve-error">{detailsError}</pre>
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
            {#if details.identityFiles.length}
              {#each details.identityFiles as f (f)}<div>{f}</div>{/each}
            {:else}—{/if}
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
      <button type="submit" class="btn primary" disabled={!sessionValid || connecting}>Connect</button>
    </form>
    {#if !sessionValid}
      <p class="field-error">Session names may contain letters, digits, “-”, “_” and “.”.</p>
    {/if}

    {#if testing}
      <p class="testing">Running ssh round trip…</p>
    {:else if test}
      <TestResultView result={test} />
    {/if}
  </div>
</div>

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
    letter-spacing: -0.015em;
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
  .resolve-error {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--red);
    font-family: var(--mono);
    font-size: 12px;
    white-space: pre-wrap;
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
    margin: -12px 0 0;
    color: var(--red);
    font-size: 12px;
  }
  .testing {
    margin: 0;
    color: var(--text-3);
    font-size: 13px;
  }
</style>
