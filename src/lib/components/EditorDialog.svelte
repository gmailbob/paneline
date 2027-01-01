<script lang="ts">
  // Popup editor for long input. It edits the same draft as the input line, and stays on the
  // pane it was opened for even if the session switches windows meanwhile.
  import { tick } from "svelte";
  import { app } from "$lib/stores/app.svelte";

  const target = $derived(app.editor);
  const conn = $derived(app.conns.find((c) => c.uid === target?.uid));
  const win = $derived(
    conn?.windows.find((w) => w.panes.some((p) => p.id === target?.paneId)),
  );
  const text = $derived(conn && target ? app.draft(conn, target.paneId) : "");
  const canSend = $derived(conn?.status === "connected" && !!win);

  let dialog = $state<HTMLDialogElement | null>(null);
  let ta = $state<HTMLTextAreaElement | null>(null);

  $effect(() => {
    if (!dialog) return;
    if (target && conn && !dialog.open) {
      dialog.showModal();
      void tick().then(() => {
        ta?.focus();
        ta?.setSelectionRange(ta.value.length, ta.value.length);
      });
    } else if ((!target || !conn) && dialog.open) dialog.close();
  });

  function send() {
    if (!conn || !target || !canSend) return;
    void app.sendDraft(conn, target.paneId);
    app.closeEditor();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === "Enter" && e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      send();
    }
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="editor-title"
  onclose={() => {
    if (app.editor) app.closeEditor();
  }}
>
  {#if conn && target}
    <div class="panel">
      <header>
        <h2 id="editor-title">Edit input</h2>
        <span class="to">
          {conn.label} · {win?.name ?? "window closed"}
        </span>
      </header>
      <textarea
        bind:this={ta}
        bind:value={() => text, (v) => app.setDraft(conn, v, target.paneId)}
        class="input mono"
        aria-labelledby="editor-title"
        spellcheck="false"
        autocomplete="off"
        autocapitalize="off"
        {onkeydown}></textarea>
      <footer>
        <span class="hint">Enter adds a line. Closing keeps your text.</span>
        <button type="button" class="btn" onclick={() => app.closeEditor()}>
          Close <kbd>esc</kbd>
        </button>
        <button
          type="button"
          class="btn primary"
          disabled={!canSend}
          onclick={send}
        >
          Send <kbd>⌘⏎</kbd>
        </button>
      </footer>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    width: min(880px, calc(100vw - 64px));
    height: min(620px, calc(100vh - 64px));
    background: var(--surface);
    color: var(--text-1);
    box-shadow: 0 12px 32px var(--shadow);
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
    height: 100%;
    padding: 16px;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 10px;
    min-width: 0;
  }
  h2 {
    flex: none;
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  .to {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-3);
    font-size: 12px;
  }
  textarea.input {
    flex: 1;
    min-height: 0;
    padding: 10px 12px;
    resize: none;
    font-size: 13px;
    line-height: 20px;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .hint {
    flex: 1;
    min-width: 0;
    color: var(--text-3);
    font-size: 12px;
  }
  kbd {
    margin-left: 6px;
    font-family: var(--font);
    font-size: 11px;
    opacity: 0.65;
  }
</style>
