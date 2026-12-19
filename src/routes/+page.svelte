<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "$lib/stores/app.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import HostDetails from "$lib/components/HostDetails.svelte";
  import NewConnectionDialog from "$lib/components/NewConnectionDialog.svelte";
  import WindowTabs from "$lib/components/WindowTabs.svelte";
  import TerminalView from "$lib/components/TerminalView.svelte";
  import Composer from "$lib/components/Composer.svelte";

  let dialogOpen = $state(false);

  const shown = $derived(app.shown);
  const host = $derived(app.selectedHost);

  onMount(() => {
    void app.init();
  });

  function onkeydown(e: KeyboardEvent) {
    if (dialogOpen) return;
    // Ctrl+` toggles raw mode (also while the terminal has focus).
    if (e.ctrlKey && !e.metaKey && !e.altKey && (e.code === "Backquote" || e.key === "`")) {
      if (!shown) return;
      e.preventDefault();
      e.stopPropagation();
      app.toggleRaw();
      return;
    }
    if (!e.metaKey || e.ctrlKey || e.altKey) return;
    const k = e.key.toLowerCase();
    if (k === "n" && !e.shiftKey) {
      e.preventDefault();
      dialogOpen = true;
      return;
    }
    if (!shown || e.shiftKey) return;
    if (k === "t") {
      e.preventDefault();
      e.stopPropagation();
      app.newWindow();
    } else if (k === "k") {
      e.preventDefault();
      e.stopPropagation();
      app.focusComposer();
    } else if (/^[1-9]$/.test(e.key)) {
      e.preventDefault();
      e.stopPropagation();
      app.selectWindowAt(Number(e.key) - 1);
    }
  }
</script>

<svelte:window onkeydowncapture={onkeydown} />

<div class="app">
  <Sidebar onnew={() => (dialogOpen = true)} />

  <main>
    {#if shown}
      <WindowTabs conn={shown} />
      {#if shown.status === "reconnecting"}
        <div class="banner warn" role="status">
          <span class="spin" aria-hidden="true"></span>
          <span>Reconnecting to {shown.label}…</span>
          {#if shown.message}<span class="msg">{shown.message}</span>{/if}
        </div>
      {:else if shown.status === "error" || shown.status === "disconnected"}
        <div class="banner" class:err={shown.status === "error"} role="alert">
          <span>{shown.status === "error" ? "Connection error" : "Disconnected"}</span>
          {#if shown.message}<span class="msg mono">{shown.message}</span>{/if}
          <span class="grow"></span>
          <button type="button" class="link" onclick={() => app.reconnect(shown.uid)}>Reconnect</button>
          <button type="button" class="link" onclick={() => app.close(shown.uid)}>Close</button>
        </div>
      {/if}
      {#if app.notice}
        <div class="banner err" role="alert">
          <span class="msg mono">{app.notice}</span>
          <span class="grow"></span>
          <button type="button" class="link" onclick={() => (app.notice = null)}>Dismiss</button>
        </div>
      {/if}
      <TerminalView conn={shown} />
      <Composer conn={shown} />
    {:else if host}
      <HostDetails {host} />
    {:else}
      <div class="empty">
        <div class="empty-mark" aria-hidden="true">›_</div>
        <h1>Pick a host to connect</h1>
        <p>Choose a host from the sidebar, or add one with “New connection”.</p>
        <button type="button" class="btn" onclick={() => (dialogOpen = true)}>New connection</button>
        {#if app.notice}<p class="notice mono">{app.notice}</p>{/if}
      </div>
    {/if}
  </main>
</div>

<NewConnectionDialog bind:open={dialogOpen} />

<style>
  .app {
    display: flex;
    height: 100vh;
    min-height: 0;
  }
  main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--surface);
  }
  .banner {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
    padding: 4px 14px;
    font-size: 12px;
    border-bottom: 1px solid var(--border);
    background: var(--grey-100);
    color: var(--text-2);
    flex: none;
  }
  .banner.warn {
    background: #fdf7e7;
    border-bottom-color: #f1e2b4;
    color: #7a5a00;
  }
  .banner.err {
    background: #fdf1f1;
    border-bottom-color: #f3d3d3;
    color: #a32626;
  }
  .msg {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    opacity: 0.85;
    user-select: text;
  }
  .grow {
    flex: 1;
  }
  .link {
    border: none;
    background: transparent;
    color: inherit;
    font-weight: 600;
    font-size: 12px;
    padding: 2px 6px;
    border-radius: 5px;
    cursor: default;
  }
  .link:hover {
    background: rgba(0, 0, 0, 0.05);
  }
  .spin {
    width: 10px;
    height: 10px;
    border: 1.5px solid currentColor;
    border-top-color: transparent;
    border-radius: 50%;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 32px;
    text-align: center;
  }
  .empty-mark {
    width: 44px;
    height: 44px;
    margin-bottom: 8px;
    border: 1px solid var(--border);
    border-radius: 10px;
    display: grid;
    place-items: center;
    font-family: var(--mono);
    font-size: 15px;
    color: var(--text-3);
    background: var(--surface-2);
  }
  .empty h1 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }
  .empty p {
    margin: 0 0 8px;
    color: var(--text-3);
  }
  .notice {
    color: var(--red);
    font-size: 12px;
  }
</style>
