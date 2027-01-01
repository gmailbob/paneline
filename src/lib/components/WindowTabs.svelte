<script lang="ts">
  import { tick } from "svelte";
  import type { WindowInfo } from "$lib/api";
  import { activeWindow, app, type Conn } from "$lib/stores/app.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import SidebarToggle from "./SidebarToggle.svelte";

  let { conn }: { conn: Conn } = $props();

  const win = $derived(activeWindow(conn));
  const canAct = $derived(conn.status === "connected");

  let renaming = $state<string | null>(null);
  let renameValue = $state("");
  let renameInput = $state<HTMLInputElement | null>(null);

  let scroller = $state<HTMLDivElement | null>(null);
  let fadeL = $state(false);
  let fadeR = $state(false);

  /** The last window, whose close waits for confirmation (closing it ends the session). */
  let endingWindow = $state<WindowInfo | null>(null);
  let confirmOpen = $state(false);

  async function startRename(id: string, name: string) {
    if (!canAct) return;
    renaming = id;
    renameValue = name;
    await tick();
    renameInput?.select();
  }

  function commitRename() {
    const id = renaming;
    if (id === null) return;
    const name = renameValue.trim();
    renaming = null;
    const w = conn.windows.find((x) => x.id === id);
    if (w && name && name !== w.name)
      void app.tmux(conn, { type: "renameWindow", windowId: id, name });
    app.focusComposer();
  }

  function select(w: WindowInfo) {
    if (!w.active)
      void app.tmux(conn, { type: "selectWindow", windowId: w.id });
    else app.focusComposer();
  }

  function kill(w: WindowInfo) {
    void app.tmux(conn, { type: "killWindow", windowId: w.id });
  }

  function updateFades() {
    const el = scroller;
    if (!el) return;
    fadeL = el.scrollLeft > 1;
    fadeR = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
  }

  const FADE = 28;

  /** Scroll the strip so the active tab is fully visible, clear of the edge fades. */
  function revealActive() {
    const el = scroller;
    const tab = el?.querySelector<HTMLElement>(".tab.active");
    if (!el || !tab) return;
    const left = tab.offsetLeft; // .tabs is the offset parent (position: relative)
    const right = left + tab.offsetWidth;
    if (left - FADE < el.scrollLeft) el.scrollLeft = Math.max(0, left - FADE);
    else if (right + FADE > el.scrollLeft + el.clientWidth)
      el.scrollLeft = right + FADE - el.clientWidth;
    updateFades();
  }

  // Keep the active tab in view (⌘1…9, new windows, switches made from another tmux client).
  $effect(() => {
    void win?.id;
    void conn.windows.length;
    void tick().then(revealActive);
  });

  $effect(() => {
    const el = scroller;
    if (!el) return;
    const ro = new ResizeObserver(updateFades);
    ro.observe(el);
    return () => ro.disconnect();
  });

  function onwheel(e: WheelEvent) {
    // A plain (vertical) mouse wheel scrolls the tab strip sideways.
    if (!scroller || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
    scroller.scrollLeft += e.deltaY;
    e.preventDefault();
  }
</script>

<div class="bar">
  {#if app.settings.sidebarHidden}<SidebarToggle />{/if}
  {#if conn.windows.length === 0}
    <div class="title">
      <span class="label">{conn.label}</span>
      <span class="session">{conn.sessionName}</span>
    </div>
  {:else}
    <div
      class="tabs"
      class:fade-l={fadeL}
      class:fade-r={fadeR}
      role="tablist"
      aria-label="tmux windows"
      tabindex="-1"
      bind:this={scroller}
      onscroll={updateFades}
      {onwheel}
    >
      {#each conn.windows as w, i (w.id)}
        <div
          class="tab"
          class:active={w.active}
          role="tab"
          tabindex="0"
          aria-selected={w.active}
          title={i < 9 ? `${w.name}  (⌘${i + 1})` : w.name}
          onmousedown={(e) => {
            // Switching windows must not take focus away from the composer / terminal.
            if (renaming !== w.id) e.preventDefault();
          }}
          onclick={() => select(w)}
          ondblclick={() => startRename(w.id, w.name)}
          onkeydown={(e) => {
            if (e.target !== e.currentTarget) return;
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              select(w);
            }
          }}
        >
          <span class="idx">{w.index}</span>
          {#if renaming === w.id}
            <input
              class="rename"
              bind:this={renameInput}
              bind:value={renameValue}
              spellcheck="false"
              autocomplete="off"
              aria-label="Window name"
              onclick={(e) => e.stopPropagation()}
              onblur={commitRename}
              onkeydown={(e) => {
                e.stopPropagation();
                if (e.key === "Enter") commitRename();
                else if (e.key === "Escape") {
                  renaming = null;
                  app.focusComposer();
                }
              }}
            />
          {:else}
            <span class="name">{w.name}</span>
          {/if}
          {#if app.windowAttention(conn, w.id) && !w.active}
            {@const a = app.windowAttention(conn, w.id)}
            <span
              class="att {a}"
              title={a === "bell" ? "Needs your attention" : "New output"}
              aria-label={a === "bell" ? "Needs your attention" : "New output"}
            ></span>
          {/if}
          {#if canAct}
            {#if conn.windows.length === 1}
              <button
                type="button"
                class="close"
                title="Close window (ends the session)"
                aria-label="Close window"
                onclick={(e) => {
                  e.stopPropagation();
                  endingWindow = w;
                  confirmOpen = true;
                }}
                ondblclick={(e) => e.stopPropagation()}
              >
                ✕
              </button>
            {:else}
              <ConfirmButton
                class="close"
                title="Close window (kills its panes)"
                confirmLabel="Close?"
                onconfirm={() => kill(w)}
              >
                ✕
              </ConfirmButton>
            {/if}
          {/if}
        </div>
      {/each}
    </div>
    <button
      type="button"
      class="new"
      title="New window (⌘T)"
      aria-label="New window"
      disabled={!canAct}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => app.newWindow()}
    >
      +
    </button>
  {/if}

  {#if win && win.panes.length > 1}
    <div class="panes" role="tablist" aria-label="Panes">
      {#each win.panes as p (p.id)}
        <button
          type="button"
          role="tab"
          aria-selected={p.active}
          class:on={p.active}
          title={`${p.title} — ${p.width}×${p.height}`}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => {
            if (!p.active)
              void app.tmux(conn, { type: "selectPane", paneId: p.id });
          }}
        >
          <span class="idx">{p.index}</span><span class="pane-name">
            {p.currentCommand || "pane"}
          </span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirmOpen}
  title="End this session?"
  message={`“${endingWindow?.name ?? ""}” is the last window of session “${conn.sessionName}”. Closing it stops its programs and ends the session; Paneline then reconnects to a new, empty session.`}
  confirmLabel="End session"
  destructive
  onconfirm={() => {
    if (endingWindow) kill(endingWindow);
  }}
  onclose={() => {
    endingWindow = null;
    void tick().then(() => app.focusComposer());
  }}
/>

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 40px;
    padding: 0 10px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    flex: none;
  }
  .title {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
    flex: 1;
    padding: 0 6px;
  }
  .label {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .session {
    flex: none;
    color: var(--text-3);
    font-family: var(--mono);
    font-size: 12px;
    white-space: nowrap;
  }
  .tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
    flex: 0 1 auto;
    overflow-x: auto;
    scrollbar-width: none;
    outline: none;
    position: relative;
    --fade: 28px;
    /* Room for the focus ring of the first / last tab inside the scroll box. */
    padding: 0 2px;
  }
  .tabs::-webkit-scrollbar {
    display: none;
  }
  .tabs.fade-l {
    mask-image: linear-gradient(to right, transparent, #000 var(--fade));
  }
  .tabs.fade-r {
    mask-image: linear-gradient(to left, transparent, #000 var(--fade));
  }
  .tabs.fade-l.fade-r {
    mask-image: linear-gradient(
      to right,
      transparent,
      #000 var(--fade),
      #000 calc(100% - var(--fade)),
      transparent
    );
  }
  /* Attention marks: grey = new output, amber = bell / notification. */
  .att {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .att.output {
    background: var(--text-3);
    opacity: 0.7;
  }
  .att.bell {
    background: var(--attention);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--attention) 25%, transparent);
  }
  .tab {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 4px 0 10px;
    border-radius: 6px;
    font-size: 13px;
    color: var(--text-2);
    white-space: nowrap;
    user-select: none;
    cursor: default;
    flex: none;
  }
  .tab:hover {
    background: var(--grey-100);
  }
  .tab.active {
    background: var(--selected-bg);
    color: var(--text-1);
  }
  .tab:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  .idx {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text-3);
  }
  .name {
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rename {
    width: 120px;
    height: 20px;
    border: 1px solid var(--accent);
    border-radius: 4px;
    padding: 0 4px;
    font: inherit;
    font-size: 13px;
    outline: none;
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  /* Close buttons keep their space so tabs don't shift on hover. */
  .tab :global(.close) {
    visibility: hidden;
    border: none;
    background: transparent;
    color: var(--text-3);
    border-radius: 4px;
    min-width: 18px;
    height: 18px;
    padding: 0 3px;
    font-size: 11px;
    line-height: 18px;
    cursor: default;
  }
  .tab :global(.close:hover) {
    background: var(--hover-tint);
    color: var(--text-1);
  }
  .tab:hover :global(.close),
  .tab.active :global(.close),
  .tab :global(.close.armed),
  .tab :global(.close:focus-visible) {
    visibility: visible;
  }
  .tab :global(.close:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: -1px;
  }
  .tab :global(.close.armed),
  .tab :global(.close.armed:hover) {
    background: var(--red);
    color: #fff;
    font-weight: 500;
    padding: 0 6px;
  }
  .new {
    flex: none;
    width: 28px;
    height: 28px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-3);
    font-size: 18px;
    font-weight: 300;
    line-height: 1;
    cursor: default;
  }
  .new:hover:not(:disabled) {
    background: var(--grey-100);
    color: var(--text-1);
  }
  .new:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  .new:disabled {
    opacity: 0.4;
  }
  .panes {
    display: inline-flex;
    flex: none;
    max-width: 40%;
    margin-left: auto;
    padding: 2px;
    border-radius: 7px;
    background: var(--grey-150);
    overflow: hidden;
  }
  .panes button {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    border: none;
    background: transparent;
    font: inherit;
    font-size: 12px;
    color: var(--text-2);
    padding: 3px 10px;
    border-radius: 5px;
    cursor: default;
  }
  .panes button.on {
    background: var(--surface);
    color: var(--text-1);
    box-shadow: 0 0 0 1px var(--border);
  }
  .panes button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  .pane-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
