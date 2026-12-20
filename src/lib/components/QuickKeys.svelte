<script lang="ts">
  import { app } from "$lib/stores/app.svelte";

  let { disabled = false }: { disabled?: boolean } = $props();

  type Key = {
    label: string;
    title: string;
    bytes: () => string;
    sym?: boolean;
  };
  const keys: Key[] = [
    { label: "Esc", title: "Escape", bytes: () => "\x1b" },
    { label: "⌃C", title: "Ctrl-C (interrupt)", bytes: () => "\x03" },
    { label: "Tab", title: "Tab", bytes: () => "\t" },
    {
      label: "↑",
      title: "Up arrow",
      bytes: () => (app.appCursor() ? "\x1bOA" : "\x1b[A"),
      sym: true,
    },
    {
      label: "↓",
      title: "Down arrow",
      bytes: () => (app.appCursor() ? "\x1bOB" : "\x1b[B"),
      sym: true,
    },
    {
      label: "←",
      title: "Left arrow",
      bytes: () => (app.appCursor() ? "\x1bOD" : "\x1b[D"),
      sym: true,
    },
    {
      label: "→",
      title: "Right arrow",
      bytes: () => (app.appCursor() ? "\x1bOC" : "\x1b[C"),
      sym: true,
    },
    { label: "⌫", title: "Delete (Backspace)", bytes: () => "\x7f", sym: true },
    { label: "⌦", title: "Forward delete", bytes: () => "\x1b[3~", sym: true },
    { label: "1", title: "1", bytes: () => "1" },
    { label: "2", title: "2", bytes: () => "2" },
    { label: "3", title: "3", bytes: () => "3" },
    { label: "⏎", title: "Enter", bytes: () => "\r", sym: true },
  ];
</script>

<div class="keys" role="toolbar" aria-label="Quick keys">
  {#each keys as k (k.label)}
    <button
      type="button"
      class="key"
      class:sym={k.sym}
      title={k.title}
      {disabled}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => app.sendRaw(k.bytes())}
    >
      {k.label}
    </button>
  {/each}
</div>

<style>
  .keys {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  .key {
    min-width: 26px;
    height: 24px;
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-2);
    font-family: var(--mono);
    font-size: 11px;
    cursor: default;
  }
  /* Arrows / delete / return: the system font draws these glyphs larger and clearer than the mono font. */
  .key.sym {
    font-family: var(--font);
    font-size: 13px;
    line-height: 1;
  }
  .key:hover:not(:disabled) {
    background: var(--grey-100);
    color: var(--text-1);
    border-color: var(--border-strong);
  }
  .key:active:not(:disabled) {
    background: var(--grey-150);
  }
  .key:disabled {
    opacity: 0.45;
  }
</style>
