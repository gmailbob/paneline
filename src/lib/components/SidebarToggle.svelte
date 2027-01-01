<script lang="ts">
  // Opens / closes the left panel. While it is closed, the button carries the attention mark of
  // the connections that are listed there.
  import { app } from "$lib/stores/app.svelte";

  const closed = $derived(app.settings.sidebarHidden);
  const attention = $derived(closed ? app.elsewhereAttention : undefined);
  const label = $derived(
    closed ? "Show the left panel" : "Hide the left panel",
  );
  const mark = $derived(
    attention === "bell"
      ? "another connection needs your attention"
      : attention && "new output in another connection",
  );
</script>

<button
  type="button"
  class="toggle"
  title={`${label} (⌘B)${mark ? ` — ${mark}` : ""}`}
  aria-label={mark ? `${label}; ${mark}` : label}
  aria-expanded={!closed}
  onmousedown={(e) => e.preventDefault()}
  onclick={() => void app.toggleSidebar()}
>
  <svg
    width="16"
    height="16"
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.25"
    aria-hidden="true"
  >
    <rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2.25" />
    <path d="M6.25 2.75v10.5" />
  </svg>
  {#if attention}<span class="att {attention}"></span>{/if}
</button>

<style>
  .toggle {
    position: relative;
    flex: none;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-3);
    cursor: default;
  }
  .toggle:hover {
    background: var(--grey-150);
    color: var(--text-1);
  }
  .toggle:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  .att {
    position: absolute;
    top: 3px;
    right: 3px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-3);
  }
  .att.bell {
    background: var(--attention);
  }
</style>
