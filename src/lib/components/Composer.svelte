<script lang="ts">
  import { tick, untrack } from "svelte";
  import { app, type Conn } from "$lib/stores/app.svelte";
  import QuickKeys from "./QuickKeys.svelte";

  let { conn }: { conn: Conn } = $props();

  let ta = $state<HTMLTextAreaElement | null>(null);
  const MAX_LINES = 8;

  const connected = $derived(conn.status === "connected");
  const raw = $derived(app.raw);

  function grow() {
    if (!ta) return;
    const cs = getComputedStyle(ta);
    const line = parseFloat(cs.lineHeight) || 20;
    const pad = parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom);
    const border = parseFloat(cs.borderTopWidth) + parseFloat(cs.borderBottomWidth);
    if (ta.value === "") {
      // Empty: one line, even when the placeholder wraps in a narrow window.
      ta.style.height = `${line + pad + border}px`;
      ta.style.overflowY = "hidden";
      return;
    }
    ta.style.height = "auto";
    const max = line * MAX_LINES + pad;
    ta.style.height = `${Math.min(ta.scrollHeight, max) + border}px`;
    ta.style.overflowY = ta.scrollHeight > max ? "auto" : "hidden";
  }

  $effect(() => {
    void conn.draft;
    void tick().then(grow);
  });

  // Focus the composer when it appears (also when raw mode ends and the input line comes back)
  // or another connection is shown. The terminal takes focus instead while its pane is in raw
  // mode; TerminalView handles that on attach.
  $effect(() => {
    void conn.uid;
    const el = ta;
    untrack(() => {
      if (el && !app.raw) el.focus();
    });
  });

  $effect(() => {
    app.focusComposer = () => ta?.focus();
    return () => {
      app.focusComposer = () => {};
    };
  });

  async function setDraft(text: string, caret: "start" | "end") {
    conn.draft = text;
    await tick();
    if (!ta) return;
    const pos = caret === "end" ? text.length : 0;
    ta.setSelectionRange(pos, pos);
  }

  async function submit() {
    const text = conn.draft;
    conn.draft = "";
    const ok = await app.send(text);
    if (!ok && conn.draft === "") conn.draft = text;
  }

  function onkeydown(e: KeyboardEvent) {
    if (!ta || e.isComposing) return;
    if (e.key === "Enter" && !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey) {
      e.preventDefault();
      void submit();
      return;
    }
    if (e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return;
    const { selectionStart: s, selectionEnd: end, value } = ta;
    if (s !== end) return;
    if (e.key === "ArrowUp" && !value.slice(0, s).includes("\n")) {
      const h = conn.history;
      if (h.length === 0) return;
      if (conn.histIdx === null) {
        conn.histDraft = value;
        conn.histIdx = h.length - 1;
      } else if (conn.histIdx > 0) conn.histIdx--;
      else return;
      e.preventDefault();
      void setDraft(h[conn.histIdx], "end");
    } else if (e.key === "ArrowDown" && !value.slice(s).includes("\n")) {
      if (conn.histIdx === null) return;
      e.preventDefault();
      if (conn.histIdx < conn.history.length - 1) {
        conn.histIdx++;
        void setDraft(conn.history[conn.histIdx], "end");
      } else {
        conn.histIdx = null;
        void setDraft(conn.histDraft, "end");
      }
    }
  }
</script>

<div class="composer">
  <div class="strip">
    <QuickKeys disabled={!connected} />
    <div class="spacer"></div>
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
  </div>
  {#if raw}
    <!-- The input line is hidden in raw mode (keys go to the terminal); its draft is kept. -->
    <div class="raw-bar" role="status">
      <span class="led" aria-hidden="true"></span>
      <span class="raw-text">Raw mode — keys go straight to the terminal</span>
      <span class="raw-hint"><kbd>⌃`</kbd> to switch back</span>
      <div class="spacer"></div>
      <button
        type="button"
        class="btn back"
        disabled={!connected}
        onmousedown={(e) => e.preventDefault()}
        onclick={() => app.toggleRaw()}>Use input line</button
      >
    </div>
  {:else}
    <div class="input-row">
      <textarea
        bind:this={ta}
        bind:value={conn.draft}
        rows="1"
        class="mono"
        placeholder="Type a command — Enter to send, ⇧Enter for a new line, ↑ for history"
        spellcheck="false"
        autocomplete="off"
        autocapitalize="off"
        {onkeydown}
        oninput={() => {
          conn.histIdx = null;
        }}
      ></textarea>
      <button
        type="button"
        class="btn primary send"
        title="Send (Enter)"
        disabled={!connected}
        onmousedown={(e) => e.preventDefault()}
        onclick={submit}>Send</button
      >
    </div>
  {/if}
</div>

<style>
  .composer {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px 12px 12px;
    border-top: 1px solid var(--border);
    background: var(--surface-2);
  }
  .strip {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .spacer {
    flex: 1;
  }
  .mode {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 8px;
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
  .led {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--grey-400);
  }
  .mode.on .led {
    background: var(--accent);
  }
  kbd {
    font-family: var(--mono);
    font-size: 10px;
    color: var(--text-3);
  }
  .input-row {
    display: flex;
    align-items: flex-end;
    gap: 8px;
  }
  textarea::placeholder {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  textarea {
    flex: 1;
    resize: none;
    min-height: 38px;
    padding: 8px 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text-1);
    font-size: 13px;
    line-height: 20px;
    outline: none;
    overflow-y: hidden;
  }
  textarea:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .raw-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 4px 0 10px;
    border: 1px solid color-mix(in srgb, var(--accent) 30%, var(--border));
    border-radius: var(--radius);
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
  }
  .raw-bar .led {
    flex: none;
    background: var(--accent);
  }
  .raw-text {
    font-weight: 500;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .raw-hint {
    color: color-mix(in srgb, var(--accent-strong) 60%, var(--text-3));
  }
  .raw-hint kbd {
    color: inherit;
    font-size: 11px;
  }
  @media (max-width: 820px) {
    .raw-hint {
      display: none;
    }
  }
  .back {
    flex: none;
    height: 22px;
    padding: 0 9px;
    font-size: 12px;
  }
  .send {
    height: 38px;
  }
</style>
