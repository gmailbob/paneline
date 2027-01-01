<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "$lib/stores/app.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import HostDetails from "$lib/components/HostDetails.svelte";
  import NewConnectionDialog from "$lib/components/NewConnectionDialog.svelte";
  import WindowTabs from "$lib/components/WindowTabs.svelte";
  import TerminalView from "$lib/components/TerminalView.svelte";
  import Composer from "$lib/components/Composer.svelte";
  import ConnectionError from "$lib/components/ConnectionError.svelte";
  import ErrorView from "$lib/components/ErrorView.svelte";
  import EditorDialog from "$lib/components/EditorDialog.svelte";
  import FindBar from "$lib/components/FindBar.svelte";
  import SidebarToggle from "$lib/components/SidebarToggle.svelte";

  let dialogOpen = $state(false);
  let findBar = $state<FindBar | null>(null);

  const shown = $derived(app.shown);
  const host = $derived(app.selectedHost);

  onMount(() => {
    void app.init();
  });

  function onkeydown(e: KeyboardEvent) {
    // Shortcuts only with a modifier, never while composing text (IME) or while a modal is up.
    if (e.isComposing || e.keyCode === 229) return;
    if (dialogOpen || document.querySelector("dialog[open]")) return;
    // Ctrl+` toggles raw mode (also while the terminal has focus).
    if (
      e.ctrlKey &&
      !e.metaKey &&
      !e.altKey &&
      !e.shiftKey &&
      (e.key === "`" || e.code === "Backquote")
    ) {
      if (!shown) return;
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat) app.toggleRaw();
      return;
    }
    // ⌘+ / ⌘= / ⌘− / ⌘0: terminal font size (⌘+ is ⌘⇧= on most layouts, so before the
    // no-Shift rule below).
    if (
      e.metaKey &&
      !e.ctrlKey &&
      !e.altKey &&
      ["+", "=", "-", "_", "0"].includes(e.key)
    ) {
      e.preventDefault();
      e.stopPropagation();
      app.bumpFontSize(
        e.key === "0" ? 0 : e.key === "-" || e.key === "_" ? -1 : 1,
      );
      return;
    }
    // ⌘G / ⇧⌘G: next / previous match.
    if (
      e.metaKey &&
      !e.ctrlKey &&
      !e.altKey &&
      e.key.toLowerCase() === "g" &&
      findBar
    ) {
      e.preventDefault();
      e.stopPropagation();
      findBar.step(e.shiftKey ? "previous" : "next");
      return;
    }
    if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    const k = e.key.toLowerCase();
    if (k === "n") {
      e.preventDefault();
      e.stopPropagation();
      dialogOpen = true;
      return;
    }
    if (k === "b") {
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat) void app.toggleSidebar();
      return;
    }
    if (!shown) return;
    if (k === "e") {
      e.preventDefault();
      e.stopPropagation();
      if (shown.status !== "error") app.openEditor();
    } else if (k === "f") {
      e.preventDefault();
      e.stopPropagation();
      if (findBar) findBar.focus();
      else app.openFind();
    } else if (k === "t") {
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat) app.newWindow();
    } else if (k === "k") {
      e.preventDefault();
      e.stopPropagation();
      // The input line is hidden in raw mode: bring it back (it takes focus when it appears).
      if (app.raw) app.toggleRaw();
      else app.focusComposer();
    } else if (/^[1-9]$/.test(e.key)) {
      e.preventDefault();
      e.stopPropagation();
      app.selectWindowAt(Number(e.key) - 1);
    }
  }

  /**
   * The web view's own menu has "Reload", which would throw the interface away while its
   * connections live on in the backend. Text keeps its menu (copy, paste).
   */
  function oncontextmenu(e: MouseEvent) {
    const onText =
      (e.target as Element).closest?.("input, textarea, .xterm") ||
      getSelection()?.isCollapsed === false;
    if (!onText) e.preventDefault();
  }
</script>

<svelte:window onkeydowncapture={onkeydown} {oncontextmenu} />

<div class="app">
  {#if !app.settings.sidebarHidden}
    <Sidebar onnew={() => (dialogOpen = true)} />
  {/if}

  {#snippet notice()}
    {#if app.notice}
      <div class="banner err" role="alert">
        <span class="icon" aria-hidden="true">!</span>
        <span class="msg"><ErrorView inline text={app.notice} /></span>
        <button type="button" class="link" onclick={() => app.dismissNotice()}>
          Dismiss
        </button>
      </div>
    {/if}
  {/snippet}

  <main>
    {#if app.settings.sidebarHidden && !shown}
      <div class="topbar"><SidebarToggle /></div>
    {/if}
    {#if shown}
      <WindowTabs conn={shown} />
      {#if shown.status === "error"}
        {@render notice()}
        <ConnectionError conn={shown} />
      {:else}
        <!-- Over the terminal: taking space from it would resize the remote programs twice. -->
        <div class="overlay">
          {#if app.finding}<FindBar bind:this={findBar} conn={shown} />{/if}
          {#if app.toast}
            <div class="toast" role="status">{app.toast}</div>
          {/if}
          {@render notice()}
          {#if shown.status === "reconnecting"}
            <div class="banner warn" role="status">
              <span class="spin" aria-hidden="true"></span>
              <div class="text">
                <span class="title">Reconnecting to {shown.label}…</span>
                {#if shown.message}<span class="msg">
                    <ErrorView inline text={shown.message} />
                  </span>{/if}
              </div>
              <button
                type="button"
                class="link"
                onclick={() => app.close(shown.uid)}
              >
                Disconnect
              </button>
            </div>
          {/if}
        </div>
        {#if shown.status === "disconnected"}
          <div class="banner" role="status">
            <span class="icon" aria-hidden="true">–</span>
            <div class="text">
              <span class="title">Disconnected from {shown.label}</span>
              {#if shown.message}<span class="msg">
                  <ErrorView inline text={shown.message} />
                </span>{/if}
            </div>
            <button
              type="button"
              class="link"
              onclick={() => app.reconnect(shown.uid)}
            >
              Reconnect
            </button>
            <button
              type="button"
              class="link"
              onclick={() => app.close(shown.uid)}
            >
              Close
            </button>
          </div>
        {/if}
        <TerminalView conn={shown} />
        <Composer conn={shown} />
      {/if}
    {:else if host}
      {@render notice()}
      <HostDetails {host} />
    {:else}
      {@render notice()}
      <div class="empty">
        <div class="empty-mark" aria-hidden="true">&gt;_</div>
        <h1>
          {app.hosts.length ? "Pick a host to connect" : "Add your first host"}
        </h1>
        <p>
          {app.hosts.length
            ? "Choose a host from the sidebar, or add one with “New connection”."
            : "Hosts from ~/.ssh/config appear in the sidebar. You can also add one by hand or paste an ssh command."}
        </p>
        <button type="button" class="btn" onclick={() => (dialogOpen = true)}>
          New connection… <kbd>⌘N</kbd>
        </button>
      </div>
    {/if}
  </main>
</div>

<NewConnectionDialog bind:open={dialogOpen} />
<EditorDialog />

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
  .topbar {
    flex: none;
    display: flex;
    align-items: center;
    height: 40px;
    padding: 0 10px;
  }
  .overlay {
    position: relative;
    z-index: 5;
    height: 0;
  }
  .overlay > :global(.banner) {
    box-shadow: 0 4px 12px var(--shadow-near);
  }
  .toast {
    position: absolute;
    top: 10px;
    left: 50%;
    z-index: 6;
    transform: translateX(-50%);
    padding: 5px 12px;
    border-radius: 999px;
    background: var(--text-1);
    color: var(--surface);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    box-shadow: 0 4px 14px var(--shadow);
  }
  .banner {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 7px 10px 7px 14px;
    font-size: 12px;
    line-height: 18px;
    border-bottom: 1px solid var(--border);
    background: var(--grey-100);
    color: var(--text-2);
    flex: none;
  }
  .banner.warn {
    background: var(--warn-bg);
    border-bottom-color: var(--warn-border);
    color: var(--warn-text);
  }
  .banner.err {
    background: var(--err-bg);
    border-bottom-color: var(--err-border);
    color: var(--err-text);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .title {
    font-weight: 600;
  }
  .msg {
    flex: 1;
    min-width: 0;
    max-height: 72px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 11.5px;
    user-select: text;
    -webkit-user-select: text;
  }
  .banner.err > .msg {
    font-size: 12px;
  }
  .icon {
    flex: none;
    width: 14px;
    height: 14px;
    margin-top: 2px;
    border-radius: 50%;
    background: currentColor;
    display: grid;
    place-items: center;
    font-size: 10px;
    font-weight: 700;
    line-height: 1;
  }
  .banner.err .icon {
    background: var(--red);
    color: #fff;
  }
  .banner:not(.err) .icon {
    background: var(--grey-400);
    color: #fff;
  }
  .link {
    flex: none;
    border: none;
    background: transparent;
    color: inherit;
    font-weight: 600;
    font-size: 12px;
    line-height: 18px;
    padding: 0 6px;
    border-radius: 5px;
    cursor: default;
  }
  .link:hover {
    background: var(--hover-tint);
  }
  .link:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 0;
  }
  .spin {
    flex: none;
    width: 11px;
    height: 11px;
    margin-top: 3.5px;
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
  /* The app icon's look: blue gradient tile, prompt in the top-left. */
  .empty-mark {
    box-sizing: border-box;
    width: 44px;
    height: 44px;
    margin-bottom: 8px;
    padding: 6px 0 0 7px;
    border: 1px solid #2a5bd0;
    border-radius: 10px;
    display: grid;
    place-items: start;
    font-family: var(--mono);
    font-size: 15px;
    font-weight: 600;
    line-height: 1;
    letter-spacing: -0.06em;
    color: #ffffff;
    background: linear-gradient(150deg, #4e8dff 0%, #3065e1 100%);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.22),
      0 2px 6px rgba(48, 101, 225, 0.22);
  }
  .empty h1 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }
  .empty p {
    max-width: 360px;
    margin: 0 0 8px;
    color: var(--text-3);
    line-height: 1.5;
  }
  kbd {
    margin-left: 8px;
    font-family: var(--font);
    font-size: 12px;
    color: var(--text-3);
  }
</style>
