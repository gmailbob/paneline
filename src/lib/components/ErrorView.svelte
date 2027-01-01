<script lang="ts">
  // An ssh / backend error for people: a one-line summary, an optional "Hide host" action for
  // git-only servers, and the original text (with Paneline's echoed scripts collapsed) under a
  // "Details" disclosure. `inline` is the compact form used inside banners.
  import type { ConnTarget } from "$lib/api";
  import { codeSegments, explainError } from "$lib/errors";
  import { app } from "$lib/stores/app.svelte";

  let {
    text,
    title,
    target = null,
    hostId = null,
    inline = false,
    alert = true,
  }: {
    text: string | null | undefined;
    title?: string;
    target?: ConnTarget | null;
    /** Enables the "Hide host" action for hosts that don't run commands. */
    hostId?: string | null;
    inline?: boolean;
    /** role="alert" on the box (off when the container already is one). */
    alert?: boolean;
  } = $props();

  const hidden = $derived(!!hostId && app.isHidden(hostId));
  const e = $derived(
    explainError(text, { target, canHide: !!hostId && !hidden && !inline }),
  );
  const offerHide = $derived(e.kind === "noCommands" && !!hostId && !inline);
  let open = $state(false);
</script>

{#snippet summary()}
  {#each codeSegments(e.summary) as seg, i (i)}{#if i % 2}<code>
        {seg}
      </code>{:else}{seg}{/if}{/each}
{/snippet}

{#if inline}
  <span class="inline">
    {#if e.kind === "unknown"}
      <span class="raw mono">{e.details}</span>
    {:else}
      <span class="sum">{@render summary()}</span>
      {#if e.details}
        <button
          type="button"
          class="toggle"
          aria-expanded={open}
          onclick={() => (open = !open)}
        >
          {open ? "Hide details" : "Details"}
        </button>
        {#if open}<span class="raw mono block">{e.details}</span>{/if}
      {/if}
    {/if}
  </span>
{:else}
  <div class="err" role={alert ? "alert" : undefined}>
    {#if title}<div class="title">{title}</div>{/if}
    <div class="panel">
      <p class="summary">{@render summary()}</p>
      {#if offerHide}
        <div class="actions">
          {#if hidden}
            <span class="done">Hidden from the host list.</span>
            <button
              type="button"
              class="link"
              onclick={() => hostId && app.setHidden(hostId, false)}
            >
              Unhide
            </button>
          {:else}
            <button
              type="button"
              class="btn sm"
              onclick={() => hostId && app.setHidden(hostId, true)}
            >
              Hide host
            </button>
          {/if}
        </div>
      {/if}
      {#if e.details}
        <details open={e.kind === "unknown"}>
          <summary>Details</summary>
          <pre class="mono">{e.details}</pre>
        </details>
      {/if}
    </div>
  </div>
{/if}

<style>
  .title {
    margin-bottom: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--red);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--red) 22%, var(--border));
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--red) 4%, var(--surface));
  }
  .summary {
    margin: 0;
    color: var(--text-1);
    font-size: 13px;
    line-height: 1.45;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }
  code {
    padding: 0 3px;
    border-radius: 4px;
    background: var(--hover-tint);
    font-family: var(--mono);
    font-size: 0.92em;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .done {
    color: var(--text-2);
    font-size: 12px;
  }
  .btn.sm {
    height: 24px;
    padding: 0 10px;
    font-size: 12px;
  }
  .link,
  .toggle {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font-size: 12px;
    font-weight: 500;
    cursor: default;
  }
  .link:hover,
  .toggle:hover {
    text-decoration: underline;
  }
  .link:focus-visible,
  .toggle:focus-visible,
  summary:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
    border-radius: 3px;
  }
  details summary {
    width: max-content;
    color: var(--text-2);
    font-size: 12px;
    cursor: default;
    user-select: none;
  }
  details summary:hover {
    color: var(--text-1);
  }
  pre {
    margin: 6px 0 0;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-2);
    font-size: 11.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 180px;
    overflow: auto;
  }
  .inline {
    display: inline;
  }
  .toggle {
    margin-left: 6px;
    color: inherit;
    font-weight: 600;
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, currentColor 40%, transparent);
  }
  .raw {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 11.5px;
    user-select: text;
    -webkit-user-select: text;
  }
  .raw.block {
    display: block;
    margin-top: 2px;
    opacity: 0.85;
  }
</style>
