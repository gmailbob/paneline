<script lang="ts">
  import type { HostEntry } from "$lib/api";
  import { app } from "$lib/stores/app.svelte";
  import StatusDot from "./StatusDot.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import ContextMenu, { type MenuItem } from "./ContextMenu.svelte";
  import AppearancePicker from "./AppearancePicker.svelte";

  let { onnew }: { onnew: () => void } = $props();

  const visibleHosts = $derived(app.hosts.filter((h) => !app.isHidden(h.id)));
  const hiddenHosts = $derived(app.hosts.filter((h) => app.isHidden(h.id)));
  const configHosts = $derived(
    visibleHosts.filter((h) => h.source === "sshConfig"),
  );
  const savedHosts = $derived(visibleHosts.filter((h) => h.source === "saved"));
  const selectedHostId = $derived(
    app.view.kind === "host" ? app.view.hostId : null,
  );
  const shownUid = $derived(app.view.kind === "conn" ? app.view.uid : null);

  /** Show a connection; focus then goes to its composer (or terminal, in raw mode). */
  function showConn(uid: number) {
    if (shownUid !== uid) app.view = { kind: "conn", uid };
    else if (app.raw) app.focusTerminal();
    else app.focusComposer();
  }

  // ---- right-click menu on host rows ----
  let menu = $state<{
    x: number;
    y: number;
    host: HostEntry;
    row: HTMLElement;
  } | null>(null);
  let deleteTarget = $state<HostEntry | null>(null);
  let deleteOpen = $state(false);

  function openMenu(e: MouseEvent, host: HostEntry) {
    e.preventDefault();
    const row = e.currentTarget as HTMLElement;
    let { clientX: x, clientY: y } = e;
    if (x === 0 && y === 0) {
      // Context-menu key / Shift+F10: no pointer position.
      const r = row.getBoundingClientRect();
      x = r.left + 24;
      y = r.bottom;
    }
    menu = { x, y, host, row };
  }

  function closeMenu(restoreFocus: boolean) {
    const row = menu?.row;
    menu = null;
    if (restoreFocus) row?.focus();
  }

  function menuItems(h: HostEntry): MenuItem[] {
    const hidden = app.isHidden(h.id);
    const items: MenuItem[] = [
      {
        label: hidden ? "Unhide host" : "Hide host",
        onselect: () => void app.setHidden(h.id, !hidden),
      },
      {
        label: app.isMuted(h.id)
          ? "Unmute notifications"
          : "Mute notifications",
        onselect: () => void app.setMuted(h.id, !app.isMuted(h.id)),
      },
    ];
    if (h.source === "saved")
      items.push({
        label: "Delete connection…",
        destructive: true,
        onselect: () => {
          deleteTarget = h;
          deleteOpen = true;
        },
      });
    return items;
  }

  function selectHost(h: HostEntry) {
    app.view = { kind: "host", hostId: h.id };
  }

  function describe(h: (typeof app.hosts)[number]): string {
    const t = h.target;
    if (t.kind === "alias") return t.alias;
    return `${t.user ? t.user + "@" : ""}${t.host}${t.port ? ":" + t.port : ""}`;
  }
</script>

{#snippet hostRow(h: HostEntry, hidden: boolean)}
  <li>
    <div
      class="item"
      class:selected={selectedHostId === h.id}
      class:dimmed={hidden}
      role="button"
      tabindex="0"
      title={h.source === "saved" ? `${h.name} — ${describe(h)}` : h.name}
      onclick={() => selectHost(h)}
      oncontextmenu={(e) => openMenu(e, h)}
      onkeydown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          selectHost(h);
        }
      }}
    >
      {#if h.source === "saved"}
        <span class="badge saved" aria-hidden="true">★</span>
      {:else}
        <span class="badge ssh" aria-hidden="true">&gt;_</span>
      {/if}
      <span class="name">{h.name}</span>
      {#if app.isMuted(h.id)}
        <svg
          class="muted"
          width="12"
          height="12"
          viewBox="0 0 16 16"
          fill="none"
          stroke="currentColor"
          stroke-width="1.4"
          stroke-linecap="round"
          stroke-linejoin="round"
          role="img"
          aria-label="Notifications muted"
        >
          <title>Notifications muted</title>
          <path d="M4.5 6.5a3.5 3.5 0 0 1 6.2-2.2M11.5 7v2.5l1.5 2H5.5" />
          <path d="M6.8 13.5a1.4 1.4 0 0 0 2.4 0" />
          <path d="M2.5 2.5l11 11" />
        </svg>
      {/if}
      {#if hidden}
        <button
          type="button"
          class="text-btn hover-only"
          title="Show this host in the list again"
          onclick={(e) => {
            e.stopPropagation();
            void app.setHidden(h.id, false);
          }}
        >
          Unhide
        </button>
      {:else}
        <button
          type="button"
          class="icon-btn hover-only"
          title="Hide host (it moves to “Hidden” at the bottom)"
          aria-label={`Hide ${h.name}`}
          onclick={(e) => {
            e.stopPropagation();
            void app.setHidden(h.id, true);
          }}
        >
          <svg
            width="14"
            height="14"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.3"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path
              d="M1.75 8s2.3-4.25 6.25-4.25S14.25 8 14.25 8 11.95 12.25 8 12.25 1.75 8 1.75 8z"
            />
            <circle cx="8" cy="8" r="1.9" />
            <path d="M2.5 13.5l11-11" />
          </svg>
        </button>
      {/if}
      {#if h.source === "saved"}
        <ConfirmButton
          class="hover-only"
          title="Delete saved connection"
          confirmLabel="Delete"
          onconfirm={() => app.deleteHost(h.id)}
        >
          ✕
        </ConfirmButton>
      {/if}
    </div>
  </li>
{/snippet}

<aside class="sidebar">
  <header class="brand">
    <span>Persistent tmux manager</span>
  </header>

  <div class="scroll">
    {#if app.conns.length > 0}
      <section>
        <h2>Connections</h2>
        <ul>
          {#each app.conns as c (c.uid)}
            <li>
              <div
                class="item"
                class:selected={shownUid === c.uid}
                role="button"
                tabindex="0"
                title={`${c.label} — session ${c.sessionName}`}
                onclick={() => showConn(c.uid)}
                onkeydown={(e) => {
                  if (e.target !== e.currentTarget) return;
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    showConn(c.uid);
                  }
                }}
              >
                <StatusDot status={c.status} />
                <span class="name">{c.label}</span>
                {#if app.connAttention(c) && !(app.view.kind === "conn" && app.view.uid === c.uid)}
                  {@const a = app.connAttention(c)}
                  <span
                    class="att {a}"
                    title={a === "bell"
                      ? "A window needs your attention"
                      : "New output"}
                    aria-label={a === "bell"
                      ? "A window needs your attention"
                      : "New output"}
                  ></span>
                {/if}
                <span class="meta">{c.sessionName}</span>
                <button
                  type="button"
                  class="icon-btn hover-only"
                  title={c.status === "disconnected" || c.status === "error"
                    ? "Close"
                    : "Disconnect (the tmux session keeps running)"}
                  aria-label={c.status === "disconnected" ||
                  c.status === "error"
                    ? "Close"
                    : "Disconnect"}
                  onclick={(e) => {
                    e.stopPropagation();
                    void app.close(c.uid);
                  }}
                >
                  ✕
                </button>
              </div>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    <section>
      <div class="section-head">
        <h2>Hosts</h2>
        <button
          type="button"
          class="icon-btn add"
          title="New connection"
          aria-label="New connection"
          onclick={onnew}
        >
          +
        </button>
      </div>

      {#if app.hostsError}
        <p class="error">{app.hostsError}</p>
      {/if}

      {#if configHosts.length > 0}
        <h3>~/.ssh/config</h3>
        <ul>
          {#each configHosts as h (h.id)}{@render hostRow(h, false)}{/each}
        </ul>
      {/if}

      {#if savedHosts.length > 0}
        <h3>Saved</h3>
        <ul>
          {#each savedHosts as h (h.id)}{@render hostRow(h, false)}{/each}
        </ul>
      {/if}

      {#if hiddenHosts.length > 0}
        <button
          type="button"
          class="group-toggle"
          aria-expanded={app.hiddenOpen}
          title={app.hiddenOpen ? "Collapse hidden hosts" : "Show hidden hosts"}
          onclick={() => (app.hiddenOpen = !app.hiddenOpen)}
        >
          <svg
            class="chev"
            class:open={app.hiddenOpen}
            width="10"
            height="10"
            viewBox="0 0 10 10"
            aria-hidden="true"
          >
            <path
              d="M3.5 2l3 3-3 3"
              fill="none"
              stroke="currentColor"
              stroke-width="1.4"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>
          Hidden ({hiddenHosts.length})
        </button>
        {#if app.hiddenOpen}
          <ul class="hidden-list">
            {#each hiddenHosts as h (h.id)}{@render hostRow(h, true)}{/each}
          </ul>
        {/if}
      {/if}

      {#if app.hostsLoaded && app.hosts.length === 0 && !app.hostsError}
        <p class="hint">
          No hosts yet. Hosts from ~/.ssh/config show up here; add others with
          “New connection”.
        </p>
      {/if}
    </section>
  </div>

  <footer>
    <button type="button" class="btn new" onclick={onnew}>
      New connection
    </button>
    <AppearancePicker />
  </footer>
</aside>

{#if menu}
  <ContextMenu
    x={menu.x}
    y={menu.y}
    items={menuItems(menu.host)}
    onclose={closeMenu}
  />
{/if}

<ConfirmDialog
  bind:open={deleteOpen}
  title={`Delete “${deleteTarget?.name ?? ""}”?`}
  message="The saved connection is removed from Paneline. Nothing changes on the host, and its tmux sessions keep running."
  confirmLabel="Delete"
  destructive
  onconfirm={() => deleteTarget && app.deleteHost(deleteTarget.id)}
/>

<style>
  .sidebar {
    width: 240px;
    flex: none;
    display: flex;
    flex-direction: column;
    background: var(--sidebar-bg);
    border-right: 1px solid var(--border);
    min-height: 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 16px 16px 12px;
    font-weight: 600;
    font-size: 14px;
    letter-spacing: -0.01em;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 0 8px 8px;
  }
  section + section {
    margin-top: 16px;
  }
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-right: 4px;
  }
  h2 {
    margin: 0;
    padding: 6px 8px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-3);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  h3 {
    margin: 6px 0 2px;
    padding: 0 8px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-3);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 28px;
    padding: 0 6px 0 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-1);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: default;
    user-select: none;
  }
  .item:hover {
    background: var(--grey-150);
  }
  .item.selected {
    background: var(--selected-bg);
  }
  .item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    flex: 0 1 auto;
    max-width: 38%;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-3);
    font-family: var(--mono);
    font-size: 11px;
  }
  .muted {
    flex: none;
    color: var(--text-3);
  }
  /* Attention marks: grey = new output, amber = bell / notification. */
  .att {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .att.output {
    background: var(--text-3);
    opacity: 0.7;
  }
  .att.bell {
    background: #f08c00;
    box-shadow: 0 0 0 2px color-mix(in srgb, #f08c00 25%, transparent);
  }
  /* Host-kind badges: same rounded tile, different glyph and colour. */
  .badge {
    flex: none;
    display: grid;
    place-items: center;
    box-sizing: border-box;
    width: 18px;
    height: 18px;
    border: 1px solid;
    border-radius: 5px;
    font-family: var(--mono);
    font-weight: 600;
    line-height: 1;
    letter-spacing: -0.02em;
  }
  /* A tiny copy of the app icon: its blue gradient, prompt in the top-left. */
  .badge.ssh {
    place-items: start;
    padding: 2px 0 0 2.5px;
    border-color: #2a5bd0;
    background: linear-gradient(150deg, #4e8dff 0%, #3065e1 100%);
    box-shadow: inset 0 0.5px 0 rgba(255, 255, 255, 0.3);
    color: #ffffff;
    text-shadow: 0 0.5px 0 rgba(16, 40, 110, 0.35);
    font-size: 8px;
    letter-spacing: -0.06em;
  }
  .badge.saved {
    border-color: color-mix(in srgb, var(--accent) 40%, var(--border));
    background: color-mix(in srgb, var(--accent) 8%, white);
    color: var(--accent);
    font-family: var(--font);
    font-size: 11px;
  }
  .item :global(.hover-only) {
    visibility: hidden;
  }
  .item:hover :global(.hover-only),
  .item:focus-within :global(.hover-only),
  .item.selected :global(.hover-only),
  .item :global(.hover-only.armed),
  .item :global(.hover-only:focus-visible) {
    visibility: visible;
  }
  .icon-btn {
    flex: none;
  }
  .icon-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -1px;
  }
  .icon-btn {
    border: none;
    background: transparent;
    color: var(--text-3);
    border-radius: 5px;
    width: 20px;
    height: 20px;
    font-size: 12px;
    line-height: 20px;
    padding: 0;
    cursor: default;
  }
  .icon-btn:hover {
    background: var(--grey-200);
    color: var(--text-1);
  }
  .icon-btn svg {
    display: block;
    margin: auto;
  }
  .text-btn {
    flex: none;
    height: 20px;
    padding: 0 6px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--accent);
    font-size: 11.5px;
    font-weight: 500;
    cursor: default;
  }
  .text-btn:hover {
    background: var(--accent-soft);
  }
  .text-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -1px;
  }
  .item.dimmed .badge,
  .item.dimmed .name {
    opacity: 0.5;
  }
  .group-toggle {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 100%;
    margin: 10px 0 2px;
    padding: 3px 8px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-3);
    font-size: 11px;
    font-weight: 500;
    text-align: left;
    cursor: default;
  }
  .group-toggle:hover {
    color: var(--text-2);
    background: var(--grey-150);
  }
  .group-toggle:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  .chev {
    flex: none;
    transition: transform 120ms ease;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .icon-btn.add {
    font-size: 16px;
  }
  .error {
    margin: 4px 8px;
    color: var(--red);
    font-size: 12px;
  }
  .hint {
    margin: 4px 8px;
    color: var(--text-3);
    font-size: 12px;
    line-height: 1.45;
  }
  footer {
    position: relative;
    display: flex;
    gap: 6px;
    padding: 12px;
    border-top: 1px solid var(--border);
  }
  .new {
    flex: 1;
    min-width: 0;
  }
</style>
