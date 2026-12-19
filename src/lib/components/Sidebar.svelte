<script lang="ts">
  import { app } from "$lib/stores/app.svelte";
  import StatusDot from "./StatusDot.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";

  let { onnew }: { onnew: () => void } = $props();

  const configHosts = $derived(app.hosts.filter((h) => h.source === "sshConfig"));
  const savedHosts = $derived(app.hosts.filter((h) => h.source === "saved"));
  const selectedHostId = $derived(app.view.kind === "host" ? app.view.hostId : null);
  const shownUid = $derived(app.view.kind === "conn" ? app.view.uid : null);

  /** Show a connection; focus then goes to its composer (or terminal, in raw mode). */
  function showConn(uid: number) {
    if (shownUid !== uid) app.view = { kind: "conn", uid };
    else if (app.raw) app.focusTerminal();
    else app.focusComposer();
  }

  function describe(h: (typeof app.hosts)[number]): string {
    const t = h.target;
    if (t.kind === "alias") return t.alias;
    return `${t.user ? t.user + "@" : ""}${t.host}${t.port ? ":" + t.port : ""}`;
  }
</script>

<aside class="sidebar">
  <header class="brand">
    <span class="logo" aria-hidden="true"></span>
    <span>Paneline</span>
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
                <span class="meta">{c.sessionName}</span>
                <button
                  type="button"
                  class="icon-btn hover-only"
                  title={c.status === "disconnected" || c.status === "error" ? "Close" : "Disconnect (the tmux session keeps running)"}
                  aria-label={c.status === "disconnected" || c.status === "error" ? "Close" : "Disconnect"}
                  onclick={(e) => {
                    e.stopPropagation();
                    void app.close(c.uid);
                  }}>✕</button
                >
              </div>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    <section>
      <div class="section-head">
        <h2>Hosts</h2>
        <button type="button" class="icon-btn add" title="New connection" aria-label="New connection" onclick={onnew}
          >+</button
        >
      </div>

      {#if app.hostsError}
        <p class="error">{app.hostsError}</p>
      {/if}

      {#if configHosts.length > 0}
        <h3>~/.ssh/config</h3>
        <ul>
          {#each configHosts as h (h.id)}
            <li>
              <button
                type="button"
                class="item"
                class:selected={selectedHostId === h.id}
                title={h.name}
                onclick={() => (app.view = { kind: "host", hostId: h.id })}
              >
                <span class="glyph" aria-hidden="true">›_</span>
                <span class="name">{h.name}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      {#if savedHosts.length > 0}
        <h3>Saved</h3>
        <ul>
          {#each savedHosts as h (h.id)}
            <li>
              <div
                class="item"
                class:selected={selectedHostId === h.id}
                role="button"
                tabindex="0"
                title={`${h.name} — ${describe(h)}`}
                onclick={() => (app.view = { kind: "host", hostId: h.id })}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") app.view = { kind: "host", hostId: h.id };
                }}
              >
                <span class="glyph saved" aria-hidden="true">★</span>
                <span class="name">{h.name}</span>
                <ConfirmButton class="hover-only" title="Delete saved connection" confirmLabel="Delete" onconfirm={() => app.deleteHost(h.id)}
                  >✕</ConfirmButton
                >
              </div>
            </li>
          {/each}
        </ul>
      {/if}

      {#if app.hostsLoaded && app.hosts.length === 0 && !app.hostsError}
        <p class="hint">No hosts yet. Hosts from ~/.ssh/config show up here; add others with “New connection”.</p>
      {/if}
    </section>
  </div>

  <footer>
    <button type="button" class="btn new" onclick={onnew}>New connection</button>
  </footer>
</aside>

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
  .logo {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: linear-gradient(135deg, var(--accent) 0 50%, color-mix(in srgb, var(--accent) 55%, white) 50% 100%);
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
  .glyph {
    width: 16px;
    flex: none;
    text-align: center;
    font-family: var(--mono);
    font-size: 10px;
    color: var(--text-3);
  }
  .glyph.saved {
    color: var(--accent);
    font-size: 11px;
  }
  .item :global(.hover-only) {
    visibility: hidden;
  }
  .item:hover :global(.hover-only),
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
    padding: 12px;
    border-top: 1px solid var(--border);
  }
  .new {
    width: 100%;
  }
</style>
