<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "$lib/backend";
  import {
    activePane,
    activeWindow,
    app,
    errText,
    type Conn,
  } from "$lib/stores/app.svelte";
  import { terminals } from "$lib/terminals";

  let { conn }: { conn: Conn } = $props();

  let container = $state<HTMLDivElement | null>(null);

  const pane = $derived(activePane(conn));
  const connId = $derived(conn.id);
  const paneId = $derived(pane?.id ?? null);
  const raw = $derived(app.raw);
  // The whole terminal area (padding, the space beside the pane's cells, the scrollbar track and
  // the connecting / waiting states) takes the preset's colours, so there is no frame around it.
  const colors = $derived(app.termPreset.theme);

  /**
   * Measure the area, request the client size (debounced) and size the terminal to the pane.
   * `claim`: the pane came into view or the app to the front, so if something else attached to
   * the session has taken over its size meanwhile, take it back.
   */
  function fit(claim = false) {
    if (!container || !connId || !paneId) return;
    const entry = terminals.get(connId, paneId);
    if (!entry || container.clientWidth === 0 || container.clientHeight === 0)
      return;
    const dims = entry.fit.proposeDimensions();
    if (
      !dims ||
      !Number.isFinite(dims.cols) ||
      !Number.isFinite(dims.rows) ||
      dims.cols < 2 ||
      dims.rows < 1
    )
      return;
    const p = pane;
    const taken =
      (activeWindow(conn)?.panes.length ?? 0) > 1 ||
      p?.width !== dims.cols ||
      p?.height !== dims.rows;
    app.requestResize(connId, dims.cols, dims.rows, claim && taken);
    // tmux decides the pane size (splits, other clients); mirror it so wrapping matches.
    const cols = p && p.width > 0 ? p.width : dims.cols;
    const rows = p && p.height > 0 ? p.height : dims.rows;
    terminals.resize(entry, cols, rows);
  }

  // Attach (lazily create) the active pane's terminal.
  $effect(() => {
    if (!container || !connId || !paneId) {
      container?.replaceChildren(); // not the previous connection's terminal
      return;
    }
    const el = container;
    const id = connId;
    const pid = paneId;
    untrack(() => {
      const { entry, needsRestore } = terminals.attach(id, pid, el);
      fit(true); // before the redraw, which is laid out for the pane's size
      terminals.syncMouse(id, pid);
      if (terminals.takeStale(id, pid) || needsRestore)
        api.requestRestore(id, pid).catch((e) => app.flash(errText(e)));
      // The renderer measures cells asynchronously after open(); fit again once it has.
      requestAnimationFrame(() => fit());
      void document.fonts?.ready.then(() => fit());
      if (!app.mayTakeFocus()) return;
      if (app.isRaw(id, pid)) entry.term.focus();
      else app.focusComposer();
    });
  });

  // Back in front: see `claim` above.
  $effect(() => {
    if (app.appActive) untrack(() => fit(true));
  });

  // Raw mode gives the mouse to the pane's program, the input line keeps it here.
  $effect(() => {
    void raw;
    if (connId && paneId) terminals.syncMouse(connId, paneId);
  });

  // Follow pane size changes from layout snapshots.
  $effect(() => {
    void pane?.width;
    void pane?.height;
    void conn.status;
    fit();
  });

  // A font or size change alters the cell size but not the container: refit once xterm has
  // re-measured (and once a newly used font has loaded).
  $effect(() => {
    void app.termFont;
    void app.termFontSize;
    requestAnimationFrame(() => fit());
    void document.fonts?.ready.then(() => fit());
  });

  $effect(() => {
    if (!container) return;
    const ro = new ResizeObserver(() => fit());
    ro.observe(container);
    return () => ro.disconnect();
  });

  $effect(() => {
    app.focusTerminal = () => {
      if (connId && paneId) terminals.get(connId, paneId)?.term.focus();
    };
    return () => {
      app.focusTerminal = () => {};
    };
  });
</script>

<div
  class="wrap"
  class:raw
  style:--term-bg={colors.background}
  style:--term-fg={colors.foreground}
>
  <div class="term" bind:this={container}></div>
  {#if !pane}
    <div class="placeholder">
      {#if conn.status === "connecting" || conn.status === "reconnecting"}
        <span class="spinner" aria-hidden="true"></span>
        <span>
          {conn.status === "connecting" ? "Connecting to" : "Reconnecting to"}
          {conn.label}…
        </span>
      {:else if conn.status === "error"}
        <span>Could not connect to {conn.label}.</span>
      {:else if conn.status === "disconnected"}
        <span>Disconnected.</span>
      {:else}
        <span>Waiting for tmux…</span>
      {/if}
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    padding: 10px 4px 6px 14px;
    background: var(--term-bg);
    box-shadow: inset 2px 0 0 transparent;
    transition: box-shadow 120ms ease;
  }
  .wrap.raw {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .term {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .term :global(.term-host) {
    width: 100%;
    height: 100%;
  }
  .term :global(.xterm) {
    height: 100%;
  }
  /* xterm.css paints the viewport black; the area outside the pane's cells must match the theme. */
  .term :global(.xterm-viewport) {
    background-color: var(--term-bg) !important;
  }
  .placeholder {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: color-mix(in srgb, var(--term-fg) 62%, var(--term-bg));
    font-size: 13px;
  }
  .spinner {
    width: 14px;
    height: 14px;
    border: 2px solid color-mix(in srgb, var(--term-fg) 18%, var(--term-bg));
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
