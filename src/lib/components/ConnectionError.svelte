<script lang="ts">
  // A connection whose first attach failed: a readable summary of ssh's error (the verbatim
  // text under "Details"), with Retry / Dismiss.
  import { app, type Conn } from "$lib/stores/app.svelte";
  import ErrorView from "./ErrorView.svelte";

  let { conn }: { conn: Conn } = $props();

  let retryBtn = $state<HTMLButtonElement | null>(null);
  /** Reopened at launch, but the session has ended since; see `attach_existing_command`. */
  const gone = $derived(
    !!conn.message?.includes("no longer running on this host"),
  );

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
        <h2>
          {gone
            ? `The session on ${conn.label} has ended`
            : `Couldn’t connect to ${conn.label}`}
        </h2>
        <p class="sub">Session <span class="mono">{conn.session}</span></p>
      </div>
    </div>
    <ErrorView
      alert={false}
      text={conn.message}
      target={conn.target}
      hostId={app.hosts.some((h) => h.id === conn.hostId) ? conn.hostId : null}
    />
    <div class="row">
      <button type="button" class="btn" onclick={() => app.close(conn.uid)}>
        Dismiss
      </button>
      <button
        type="button"
        class="btn primary"
        bind:this={retryBtn}
        onclick={() => app.reconnect(conn.uid, gone)}
      >
        {gone ? "Start a new session" : "Retry"}
      </button>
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
  .row {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
