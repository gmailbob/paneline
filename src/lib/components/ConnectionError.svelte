<script lang="ts">
  // A connection whose first attach failed: ssh's own error text, verbatim, with Retry / Dismiss.
  import { app, type Conn } from "$lib/stores/app.svelte";

  let { conn }: { conn: Conn } = $props();

  let retryBtn = $state<HTMLButtonElement | null>(null);

  // Keyboard users land on Retry (Enter retries, the composer is gone while in this state).
  $effect(() => {
    void conn.uid;
    retryBtn?.focus();
  });
</script>

<div class="page">
  <div class="card" role="alert">
    <div class="head">
      <span class="icon" aria-hidden="true">!</span>
      <div class="titles">
        <h2>Couldn’t connect to {conn.label}</h2>
        <p class="sub">Session <span class="mono">{conn.session}</span> · ssh reported:</p>
      </div>
    </div>
    <pre class="ssh-error">{conn.message?.trim() || "ssh exited without an error message."}</pre>
    <div class="row">
      <button type="button" class="btn" onclick={() => app.close(conn.uid)}>Dismiss</button>
      <button type="button" class="btn primary" bind:this={retryBtn} onclick={() => app.reconnect(conn.uid)}>Retry</button>
    </div>
  </div>
</div>

<style>
  .page {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 64px 32px 32px;
  }
  .card {
    width: 100%;
    max-width: 560px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .head {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .icon {
    flex: none;
    width: 18px;
    height: 18px;
    margin-top: 1px;
    border-radius: 50%;
    background: var(--red);
    color: #fff;
    display: grid;
    place-items: center;
    font-size: 11px;
    font-weight: 700;
  }
  .titles {
    min-width: 0;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .sub {
    margin: 3px 0 0;
    color: var(--text-3);
    font-size: 12px;
  }
  .sub .mono {
    font-size: 11.5px;
    color: var(--text-2);
  }
  .ssh-error {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--red) 22%, var(--border));
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--red) 4%, white);
    color: var(--text-1);
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 320px;
    overflow: auto;
  }
  .row {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
