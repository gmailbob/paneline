<script lang="ts">
  // Modal confirmation for actions with consequences beyond the clicked item (e.g. ending a
  // tmux session). Cancel is the default button, as on macOS for destructive actions.
  import { tick } from "svelte";

  let {
    open = $bindable(false),
    title,
    message,
    confirmLabel = "OK",
    destructive = false,
    onconfirm,
    onclose,
  }: {
    open?: boolean;
    title: string;
    message: string;
    confirmLabel?: string;
    destructive?: boolean;
    onconfirm: () => void;
    onclose?: () => void;
  } = $props();

  let dialog = $state<HTMLDialogElement | null>(null);
  /** The click began on the backdrop, not as a drag (selecting text) out of the panel. */
  let pressedOutside = false;
  let cancelBtn = $state<HTMLButtonElement | null>(null);

  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
      void tick().then(() => cancelBtn?.focus());
    } else if (!open && dialog.open) dialog.close();
  });

  function confirm() {
    open = false;
    onconfirm();
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="confirm-title"
  onclose={() => {
    open = false;
    onclose?.();
  }}
  onpointerdown={(e) => (pressedOutside = e.target === dialog)}
  onclick={(e) => {
    if (e.target === dialog && pressedOutside) open = false;
  }}
>
  <div class="panel">
    <h2 id="confirm-title">{title}</h2>
    <p>{message}</p>
    <div class="row">
      <button
        type="button"
        class="btn"
        bind:this={cancelBtn}
        onclick={() => (open = false)}
      >
        Cancel
      </button>
      <button
        type="button"
        class="btn primary"
        class:danger={destructive}
        onclick={confirm}
      >
        {confirmLabel}
      </button>
    </div>
  </div>
</dialog>

<style>
  dialog {
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    width: min(380px, calc(100vw - 48px));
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
    gap: 8px;
    padding: 18px 20px 16px;
  }
  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  p {
    margin: 0 0 10px;
    color: var(--text-2);
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .row {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .btn.danger {
    border-color: var(--red);
    background: var(--red);
  }
  .btn.danger:hover:not(:disabled) {
    background: var(--red-strong);
  }
</style>
