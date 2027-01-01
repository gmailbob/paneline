<script lang="ts">
  import { app } from "$lib/stores/app.svelte";

  let { disabled = false }: { disabled?: boolean } = $props();

  type Key = {
    label: string;
    title: string;
    bytes: () => string;
    sym?: boolean;
    wide?: boolean;
  };
  // Three rows of five, in reading order: arrows as on a keyboard, 1 / 2 / 3 in a column for
  // menus such as Claude Code's permission prompts.
  const keys: Key[] = [
    { label: "Esc", title: "Escape", bytes: () => "\x1b" },
    { label: "⌫", title: "Delete (Backspace)", bytes: () => "\x7f", sym: true },
    {
      label: "↑",
      title: "Up arrow",
      bytes: () => (app.appCursor() ? "\x1bOA" : "\x1b[A"),
      sym: true,
    },
    { label: "⌦", title: "Forward delete", bytes: () => "\x1b[3~", sym: true },
    { label: "1", title: "1", bytes: () => "1" },

    { label: "Tab", title: "Tab", bytes: () => "\t" },
    {
      label: "←",
      title: "Left arrow",
      bytes: () => (app.appCursor() ? "\x1bOD" : "\x1b[D"),
      sym: true,
    },
    {
      label: "↓",
      title: "Down arrow",
      bytes: () => (app.appCursor() ? "\x1bOB" : "\x1b[B"),
      sym: true,
    },
    {
      label: "→",
      title: "Right arrow",
      bytes: () => (app.appCursor() ? "\x1bOC" : "\x1b[C"),
      sym: true,
    },
    { label: "2", title: "2", bytes: () => "2" },

    { label: "⌃C", title: "Ctrl-C (interrupt)", bytes: () => "\x03" },
    { label: "⏎", title: "Enter", bytes: () => "\r", sym: true, wide: true },
    { label: "3", title: "3", bytes: () => "3" },
  ];
</script>

<div class="keys" role="toolbar" aria-label="Quick keys">
  {#each keys as k (k.label)}
    <button
      type="button"
      class="key"
      class:sym={k.sym}
      class:wide={k.wide}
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
    flex: none;
    display: grid;
    grid-template-columns: 32px repeat(3, 28px) 26px;
    grid-auto-rows: 24px;
    gap: 3px;
  }
  .key {
    min-width: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-2);
    font-family: var(--mono);
    font-size: 11px;
    cursor: default;
  }
  .key.wide {
    grid-column: span 3;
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
