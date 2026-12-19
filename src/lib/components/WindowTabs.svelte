<script lang="ts">
  import { tick } from "svelte";
  import { activeWindow, app, type Conn } from "$lib/stores/app.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";

  let { conn }: { conn: Conn } = $props();

  const win = $derived(activeWindow(conn));
  const canAct = $derived(conn.status === "connected");

  let renaming = $state<string | null>(null);
  let renameValue = $state("");
  let renameInput = $state<HTMLInputElement | null>(null);

  async function startRename(id: string, name: string) {
    if (!canAct) return;
    renaming = id;
    renameValue = name;
    await tick();
    renameInput?.select();
  }

  function commitRename() {
    const id = renaming;
    const name = renameValue.trim();
    renaming = null;
    const w = conn.windows.find((x) => x.id === id);
    if (id && w && name && name !== w.name) void app.tmux(conn, { type: "renameWindow", windowId: id, name });
  }
</script>

<div class="bar">
  <div class="tabs" role="tablist" aria-label="tmux windows">
    {#each conn.windows as w, i (w.id)}
      <div
        class="tab"
        class:active={w.active}
        role="tab"
        tabindex="0"
        aria-selected={w.active}
        title={i < 9 ? `${w.name}  (⌘${i + 1})` : w.name}
        onclick={() => {
          if (!w.active) void app.tmux(conn, { type: "selectWindow", windowId: w.id });
        }}
        ondblclick={() => startRename(w.id, w.name)}
        onkeydown={(e) => {
          if (e.key === "Enter") void app.tmux(conn, { type: "selectWindow", windowId: w.id });
        }}
      >
        <span class="idx">{w.index}</span>
        {#if renaming === w.id}
          <input
            class="rename"
            bind:this={renameInput}
            bind:value={renameValue}
            spellcheck="false"
            onclick={(e) => e.stopPropagation()}
            onblur={commitRename}
            onkeydown={(e) => {
              e.stopPropagation();
              if (e.key === "Enter") commitRename();
              else if (e.key === "Escape") renaming = null;
            }}
          />
        {:else}
          <span class="name">{w.name}</span>
        {/if}
        {#if canAct}
          <ConfirmButton
            class="close"
            title="Close window (kills its panes)"
            confirmLabel="Close?"
            onconfirm={() => app.tmux(conn, { type: "killWindow", windowId: w.id })}>✕</ConfirmButton
          >
        {/if}
      </div>
    {/each}
    <button type="button" class="new" title="New window (⌘T)" aria-label="New window" disabled={!canAct} onclick={() => app.newWindow()}
      >+</button
    >
  </div>

  {#if win && win.panes.length > 1}
    <div class="panes" role="tablist" aria-label="Panes">
      {#each win.panes as p (p.id)}
        <button
          type="button"
          role="tab"
          aria-selected={p.active}
          class:on={p.active}
          title={`${p.title} — ${p.width}×${p.height}`}
          onclick={() => {
            if (!p.active) void app.tmux(conn, { type: "selectPane", paneId: p.id });
          }}
        >
          <span class="idx">{p.index}</span>{p.currentCommand || "pane"}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 40px;
    padding: 0 12px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    flex: none;
  }
  .tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
    flex: 1;
  }
  .tab {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 6px 0 10px;
    border-radius: 6px;
    font-size: 13px;
    color: var(--text-2);
    white-space: nowrap;
    user-select: none;
    cursor: default;
    flex: none;
  }
  .tab:hover {
    background: var(--grey-150);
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
    max-width: 180px;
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
  }
  .tab :global(.close) {
    visibility: hidden;
  }
  .tab:hover :global(.close),
  .tab.active :global(.close),
  .tab :global(.close.armed) {
    visibility: visible;
  }
  .new {
    flex: none;
    width: 28px;
    height: 28px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-3);
    font-size: 17px;
    cursor: default;
  }
  .new:hover:not(:disabled) {
    background: var(--grey-150);
    color: var(--text-1);
  }
  .new:disabled {
    opacity: 0.4;
  }
  .panes {
    display: inline-flex;
    flex: none;
    padding: 2px;
    border-radius: 7px;
    background: var(--grey-150);
  }
  .panes button {
    display: flex;
    align-items: center;
    gap: 5px;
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
</style>
