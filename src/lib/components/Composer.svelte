<script lang="ts">
  import { tick, untrack } from "svelte";
  import { app, type Conn } from "$lib/stores/app.svelte";
  import QuickKeys from "./QuickKeys.svelte";

  let { conn }: { conn: Conn } = $props();

  let ta = $state<HTMLTextAreaElement | null>(null);

  const connected = $derived(conn.status === "connected");
  const raw = $derived(app.raw);

  // Focus the composer when it appears (also when raw mode ends and the input line comes back)
  // or another connection is shown. The terminal takes focus instead while its pane is in raw
  // mode; TerminalView handles that on attach.
  $effect(() => {
    void conn.uid;
    const el = ta;
    untrack(() => {
      if (el && !app.raw && app.mayTakeFocus()) el.focus();
    });
  });

  $effect(() => {
    app.focusComposer = () => ta?.focus();
    return () => {
      app.focusComposer = () => {};
    };
  });

  // `conn` is a prop: its draft and history state change through the store, never directly.

  /** After a history step: caret at the end of the (new) text. */
  async function caretToEnd() {
    await tick();
    if (!ta) return;
    const pos = ta.value.length;
    ta.setSelectionRange(pos, pos);
  }

  function submit() {
    void app.sendDraft(conn);
  }

  function onkeydown(e: KeyboardEvent) {
    // 229: WebKit ends an IME composition before the Enter that confirmed it arrives.
    if (!ta || e.isComposing || e.keyCode === 229) return;
    if (
      e.key === "Enter" &&
      !e.shiftKey &&
      !e.altKey &&
      !e.metaKey &&
      !e.ctrlKey
    ) {
      e.preventDefault();
      submit();
      return;
    }
    if (e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return;
    const { selectionStart: s, selectionEnd: end, value } = ta;
    if (s !== end) return;
    const step =
      e.key === "ArrowUp" && !value.slice(0, s).includes("\n")
        ? app.historyBack(conn)
        : e.key === "ArrowDown" &&
          !value.slice(s).includes("\n") &&
          app.historyForward(conn);
    if (step) {
      e.preventDefault();
      void caretToEnd();
    }
  }
</script>

<div class="composer">
  <!-- Everything here has one fixed height: the terminal above never resizes while typing or
       when raw mode goes on and off. -->
  {#if raw}
    <!-- The input line is hidden in raw mode (keys go to the terminal); its draft is kept. -->
    <div class="box raw-box" role="status">
      <span class="raw-text">
        <span class="led" aria-hidden="true"></span>
        Raw mode — keys go straight to the terminal
      </span>
      <button
        type="button"
        class="btn back"
        disabled={!connected}
        onmousedown={(e) => e.preventDefault()}
        onclick={() => app.toggleRaw()}
      >
        Use input line <kbd>⌃`</kbd>
      </button>
    </div>
  {:else}
    <div class="box">
      <textarea
        bind:this={ta}
        bind:value={() => app.draft(conn), (v) => app.setDraft(conn, v)}
        rows="3"
        class="mono"
        aria-label="Input line"
        placeholder="Type a command — Enter to send, ⇧Enter for a new line, ↑ for history"
        spellcheck="false"
        autocomplete="off"
        autocapitalize="off"
        {onkeydown}></textarea>
      <button
        type="button"
        class="expand"
        title="Open in a larger editor (⌘E)"
        aria-label="Open in a larger editor"
        onmousedown={(e) => e.preventDefault()}
        onclick={() => app.openEditor()}
      >
        <svg
          width="12"
          height="12"
          viewBox="0 0 12 12"
          fill="none"
          stroke="currentColor"
          stroke-width="1.3"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path d="M7 1.5h3.5V5M10.5 1.5L7 5M5 10.5H1.5V7M1.5 10.5L5 7" />
        </svg>
      </button>
    </div>
  {/if}
  <!-- In raw mode the keyboard itself sends these. -->
  <QuickKeys disabled={!connected || raw} />
  <div class="actions">
    <button
      type="button"
      class="mode"
      class:on={raw}
      aria-pressed={raw}
      title="Raw mode: keys go straight to the terminal (Ctrl+`)"
      disabled={!connected}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => app.toggleRaw()}
    >
      <span class="led" aria-hidden="true"></span>Raw <kbd>⌃`</kbd>
    </button>
    <button
      type="button"
      class="btn primary send"
      title="Send (Enter)"
      disabled={!connected || raw}
      onmousedown={(e) => e.preventDefault()}
      onclick={submit}
    >
      Send
    </button>
  </div>
</div>

<style>
  .composer {
    flex: none;
    display: flex;
    gap: 10px;
    /* Three 20px lines, 8px padding and the border: also three 24px rows of keys, 3px apart. */
    --height: 78px;
    padding: 8px 12px 12px;
    border-top: 1px solid var(--border);
    background: var(--surface-2);
  }
  .box {
    position: relative;
    flex: 1;
    min-width: 0;
    height: var(--height);
  }
  textarea {
    display: block;
    width: 100%;
    height: 100%;
    resize: none;
    padding: 8px 32px 8px 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text-1);
    font-size: 13px;
    line-height: 20px;
    outline: none;
  }
  textarea:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .expand {
    position: absolute;
    top: 5px;
    right: 5px;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: none;
    border-radius: 5px;
    background: var(--surface);
    color: var(--text-3);
    cursor: default;
  }
  .expand:hover {
    background: var(--grey-150);
    color: var(--text-1);
  }
  .expand:focus-visible,
  .mode:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 0;
  }
  .actions {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 3px;
    width: 76px;
    height: var(--height);
  }
  .mode {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 24px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-2);
    font: inherit;
    font-size: 12px;
    cursor: default;
  }
  .mode:hover:not(:disabled) {
    border-color: var(--border-strong);
    color: var(--text-1);
  }
  .mode.on {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
    background: var(--accent-soft);
    color: var(--accent-strong);
  }
  .mode:disabled {
    opacity: 0.45;
  }
  .send {
    flex: 1;
    height: auto;
    padding: 0;
  }
  .led {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--grey-400);
  }
  .mode.on .led,
  .raw-box .led {
    background: var(--accent);
  }
  kbd {
    font-family: var(--term-mono, var(--mono));
    font-size: 10px;
    color: var(--text-3);
  }
  .raw-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 0 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 30%, var(--border));
    border-radius: var(--radius);
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-size: 12px;
    font-weight: 500;
  }
  .raw-text {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .raw-text .led {
    display: inline-block;
    margin-right: 6px;
    vertical-align: 1px;
  }
  .back {
    height: 24px;
    padding: 0 10px;
    font-size: 12px;
  }
  .back kbd {
    margin-left: 6px;
  }
</style>
