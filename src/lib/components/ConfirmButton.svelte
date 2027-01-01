<script lang="ts">
  // A small inline confirm: first click arms, second click confirms (no native dialogs, which
  // the macOS webview doesn't reliably provide). Disarms on blur / Escape / after a few seconds.
  import type { Snippet } from "svelte";

  let {
    onconfirm,
    title,
    confirmLabel = "Confirm?",
    class: cls = "",
    children,
  }: {
    onconfirm: () => void;
    title: string;
    confirmLabel?: string;
    class?: string;
    children: Snippet;
  } = $props();

  let armed = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function click(e: MouseEvent) {
    e.stopPropagation();
    if (e.detail > 1) return; // the second half of a double click confirms nothing
    if (armed) {
      armed = false;
      clearTimeout(timer);
      onconfirm();
      return;
    }
    armed = true;
    clearTimeout(timer);
    timer = setTimeout(() => (armed = false), 3000);
  }
</script>

<button
  type="button"
  class="confirm {cls}"
  class:armed
  {title}
  aria-label={armed ? confirmLabel : title}
  onclick={click}
  ondblclick={(e) => e.stopPropagation()}
  onblur={() => (armed = false)}
  onkeydown={(e) => {
    if (e.key === "Escape") armed = false;
  }}
>
  {#if armed}{confirmLabel}{:else}{@render children()}{/if}
</button>

<style>
  .confirm {
    border: none;
    background: transparent;
    color: var(--text-3);
    border-radius: 5px;
    padding: 0 4px;
    height: 18px;
    font-size: 12px;
    line-height: 18px;
    cursor: default;
  }
  .confirm:hover {
    background: var(--grey-200);
    color: var(--text-1);
  }
  .armed,
  .armed:hover {
    background: var(--red);
    color: white;
    font-weight: 500;
  }
</style>
