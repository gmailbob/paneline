<script lang="ts" module>
  export interface MenuItem {
    label: string;
    onselect: () => void;
    destructive?: boolean;
  }
</script>

<script lang="ts">
  // A tiny right-click menu at (x, y). Closes on Escape, a click elsewhere, scroll or window
  // blur. Arrow keys move between items; the first item has focus when it opens.
  import { tick } from "svelte";

  let {
    x,
    y,
    items,
    onclose,
  }: {
    x: number;
    y: number;
    items: MenuItem[];
    onclose: (restoreFocus: boolean) => void;
  } = $props();

  let el = $state<HTMLDivElement | null>(null);
  let pos = $state({ left: 0, top: 0 });

  $effect(() => {
    const m = el;
    if (!m) return;
    // Keep the menu inside the window.
    const r = m.getBoundingClientRect();
    pos = {
      left: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)),
      top: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)),
    };
    void tick().then(() =>
      m
        .querySelector<HTMLButtonElement>("button")
        ?.focus({ preventScroll: true }),
    );
  });

  $effect(() => {
    const away = (e: Event) => {
      if (el && e.target instanceof Node && el.contains(e.target)) return;
      onclose(false);
    };
    const blur = () => onclose(false);
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("scroll", away, true);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("scroll", away, true);
      window.removeEventListener("blur", blur);
    };
  });

  function onkeydown(e: KeyboardEvent) {
    const buttons = Array.from(
      el?.querySelectorAll<HTMLButtonElement>("button") ?? [],
    );
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      e.stopPropagation();
      onclose(true);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = buttons.length;
      buttons[(i + (e.key === "ArrowDown" ? 1 : n - 1) + n) % n]?.focus();
    }
  }

  function select(item: MenuItem) {
    onclose(true);
    item.onselect();
  }
</script>

<div
  class="menu"
  role="menu"
  tabindex="-1"
  bind:this={el}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  {onkeydown}
  oncontextmenu={(e) => e.preventDefault()}
>
  {#each items as item (item.label)}
    <button
      type="button"
      role="menuitem"
      class:destructive={item.destructive}
      onclick={() => select(item)}
    >
      {item.label}
    </button>
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 50;
    min-width: 160px;
    padding: 4px;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    background: var(--surface);
    box-shadow:
      0 8px 24px rgba(20, 24, 32, 0.14),
      0 1px 3px rgba(20, 24, 32, 0.08);
    display: flex;
    flex-direction: column;
    outline: none;
  }
  button {
    height: 26px;
    padding: 0 10px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-1);
    font-size: 13px;
    text-align: left;
    cursor: default;
  }
  button:hover,
  button:focus-visible {
    background: var(--accent);
    color: #fff;
    outline: none;
  }
  button.destructive {
    color: var(--red);
  }
  button.destructive:hover,
  button.destructive:focus-visible {
    background: var(--red);
    color: #fff;
  }
</style>
