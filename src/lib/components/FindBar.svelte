<script lang="ts">
  // Find in the terminal (⌘F): highlights every match in the pane in view and steps through them.
  import { tick, untrack } from "svelte";
  import { activePane, app, type Conn } from "$lib/stores/app.svelte";
  import { FIND_LIMIT, terminals } from "$lib/terminals";

  let { conn }: { conn: Conn } = $props();

  let input = $state<HTMLInputElement | null>(null);
  let index = $state(-1);
  let count = $state(0);

  const connId = $derived(conn.id);
  const paneId = $derived(activePane(conn)?.id ?? null);

  function find(dir: "next" | "previous", fresh = false) {
    if (!connId || !paneId) return;
    terminals.find(connId, paneId, app.findText, dir, fresh, (i, n) => {
      index = i;
      count = n;
    });
  }

  // Another pane in view (or other colours): search there, and leave no highlights behind. After
  // a tick, as a pane that is shown for the first time gets its terminal only now.
  $effect(() => {
    void app.termPreset.id;
    if (!connId || !paneId) return;
    const c = connId;
    const p = paneId;
    untrack(() => {
      index = -1;
      count = 0;
      void tick().then(() => {
        if (app.finding && c === connId && p === paneId) find("previous", true);
      });
    });
    return () => terminals.endFind(c, p);
  });

  $effect(() => {
    input?.focus();
    input?.select();
  });

  export function step(dir: "next" | "previous") {
    find(dir);
  }
  /** ⌘F while the bar is open. */
  export function focus() {
    input?.focus();
    input?.select();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === "Enter") {
      e.preventDefault();
      // The newest output is at the bottom: Enter goes up from there, like ↑ in a shell.
      find(e.shiftKey ? "next" : "previous");
    } else if (e.key === "Escape") {
      e.preventDefault();
      app.closeFind();
    }
  }
</script>

<div class="find" role="search">
  <input
    bind:this={input}
    bind:value={
      () => app.findText,
      (v) => {
        app.findText = v;
        find("previous", true);
      }
    }
    class="mono"
    placeholder="Find"
    aria-label="Find in the terminal"
    spellcheck="false"
    autocomplete="off"
    autocapitalize="off"
    {onkeydown}
  />
  <span class="count" class:none={app.findText !== "" && count === 0}>
    {#if app.findText === ""}{""}{:else if count === 0}No matches{:else}
      {index >= 0 ? index + 1 : "–"} of {count}{count >= FIND_LIMIT
        ? "+"
        : ""}{/if}
  </span>
  <button
    type="button"
    title="Previous, further up (Enter or ⇧⌘G)"
    aria-label="Previous match"
    disabled={count === 0}
    onmousedown={(e) => e.preventDefault()}
    onclick={() => find("previous")}
  >
    ↑
  </button>
  <button
    type="button"
    title="Next, further down (⇧Enter or ⌘G)"
    aria-label="Next match"
    disabled={count === 0}
    onmousedown={(e) => e.preventDefault()}
    onclick={() => find("next")}
  >
    ↓
  </button>
  <button
    type="button"
    title="Close (Esc)"
    aria-label="Close"
    onmousedown={(e) => e.preventDefault()}
    onclick={() => app.closeFind()}
  >
    ✕
  </button>
</div>

<style>
  .find {
    position: absolute;
    top: 8px;
    right: 18px;
    z-index: 6;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 4px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    background: var(--surface);
    box-shadow: 0 4px 14px var(--shadow);
  }
  input {
    width: 190px;
    height: 24px;
    padding: 0 8px;
    border: none;
    background: transparent;
    color: var(--text-1);
    font-size: 12px;
    outline: none;
  }
  .count {
    min-width: 66px;
    padding-right: 4px;
    color: var(--text-3);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    text-align: right;
    white-space: nowrap;
  }
  .count.none {
    color: var(--red);
  }
  button {
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-2);
    font-size: 12px;
    cursor: default;
  }
  button:hover:not(:disabled) {
    background: var(--grey-150);
    color: var(--text-1);
  }
  button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
