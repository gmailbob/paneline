<script lang="ts">
  // Sidebar-footer button + popover for the terminal colour presets. A click applies the preset
  // to every terminal at once and saves it; Escape or a click elsewhere closes the popover.
  import { tick } from "svelte";
  import { app } from "$lib/stores/app.svelte";
  import { PRESETS, type TerminalPreset } from "$lib/themes";
  import {
    FONTS,
    FONT_SIZE_MAX,
    FONT_SIZE_MIN,
    installedFonts,
  } from "$lib/fonts";

  let open = $state(false);
  let trigger = $state<HTMLButtonElement | null>(null);
  let pop = $state<HTMLDivElement | null>(null);

  const current = $derived(app.termPreset.id);
  const font = $derived(app.termFont.id);
  const size = $derived(app.termFontSize);
  // Fonts installed on this Mac, plus the saved one even if it has since been removed.
  let available = $state<Set<string>>(new Set());
  const fontChoices = $derived(
    FONTS.filter((f) => available.has(f.id) || f.id === font),
  );
  const groups = [
    { label: "Light", presets: PRESETS.filter((p) => !p.isDark) },
    { label: "Dark", presets: PRESETS.filter((p) => p.isDark) },
  ];

  async function toggle() {
    open = !open;
    if (!open) return;
    available = installedFonts();
    await tick();
    pop
      ?.querySelector<HTMLButtonElement>(".card[aria-checked='true']")
      ?.focus();
  }

  function close(restoreFocus: boolean) {
    open = false;
    if (restoreFocus) trigger?.focus();
  }

  function pick(p: TerminalPreset) {
    void app.setTerminalTheme(p.id);
  }

  $effect(() => {
    if (!open) return;
    const onpointerdown = (e: PointerEvent) => {
      const t = e.target as Node | null;
      if (t && (pop?.contains(t) || trigger?.contains(t))) return;
      close(false);
    };
    const onkeydown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      close(!!pop?.contains(document.activeElement));
    };
    // Focus moving elsewhere (Tab, a dialog opening) also closes it.
    const onfocusin = (e: FocusEvent) => {
      const t = e.target as Node | null;
      if (t && (pop?.contains(t) || trigger?.contains(t))) return;
      close(false);
    };
    const onblur = () => close(false);
    document.addEventListener("pointerdown", onpointerdown, true);
    document.addEventListener("focusin", onfocusin);
    window.addEventListener("keydown", onkeydown, true);
    window.addEventListener("blur", onblur);
    return () => {
      document.removeEventListener("pointerdown", onpointerdown, true);
      document.removeEventListener("focusin", onfocusin);
      window.removeEventListener("keydown", onkeydown, true);
      window.removeEventListener("blur", onblur);
    };
  });
</script>

<div class="anchor">
  <button
    bind:this={trigger}
    type="button"
    class="btn trigger"
    class:active={open}
    title="Appearance — terminal colours and font"
    aria-label="Appearance"
    aria-haspopup="dialog"
    aria-expanded={open}
    onclick={toggle}
  >
    <svg
      width="15"
      height="15"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      stroke-width="1.25"
      aria-hidden="true"
    >
      <path
        d="M8 1.75a6.25 6.25 0 1 0 0 12.5c.9 0 1.35-.55 1.35-1.2 0-.35-.15-.65-.35-.9-.2-.25-.35-.55-.35-.9 0-.7.55-1.25 1.25-1.25h1.5a2.85 2.85 0 0 0 2.85-2.85C14.25 4.2 11.45 1.75 8 1.75z"
        stroke-linejoin="round"
      />
      <circle cx="4.6" cy="7.4" r="0.95" fill="currentColor" stroke="none" />
      <circle cx="6.6" cy="4.6" r="0.95" fill="currentColor" stroke="none" />
      <circle cx="9.9" cy="4.6" r="0.95" fill="currentColor" stroke="none" />
    </svg>
  </button>

  {#if open}
    <div class="pop" bind:this={pop} role="dialog" aria-label="Appearance">
      <header>
        <span class="title">Appearance</span>
        <span class="sub">The app turns light or dark with the terminal</span>
      </header>
      {#each groups as g (g.label)}
        <div class="group" role="radiogroup" aria-label={`${g.label} themes`}>
          <h3>{g.label}</h3>
          <div class="grid">
            {#each g.presets as p (p.id)}
              {@const t = p.theme}
              <button
                type="button"
                class="card"
                class:current={p.id === current}
                role="radio"
                aria-checked={p.id === current}
                title={p.name}
                onclick={() => pick(p)}
              >
                <span
                  class="preview mono"
                  style:background={t.background}
                  style:color={t.foreground}
                >
                  <span class="line">
                    <span style:color={t.blue}>~/src</span>
                    <span style:color={t.green}>❯</span>
                    ls<span class="cursor" style:background={t.cursor}></span>
                  </span>
                  <span class="line">
                    <span style:color={t.yellow}>4f2a9c1</span>
                    <span style:color={t.red}>fix</span> ui
                  </span>
                  <span class="chips" aria-hidden="true">
                    {#each [t.red, t.green, t.yellow, t.blue, t.magenta, t.cyan] as c, i (i)}
                      <span class="chip" style:background={c}></span>
                    {/each}
                  </span>
                </span>
                <span class="label">
                  <span class="name">{p.name}</span>
                  {#if p.id === current}
                    <svg
                      class="check"
                      width="12"
                      height="12"
                      viewBox="0 0 12 12"
                      aria-hidden="true"
                    >
                      <path
                        d="M2.5 6.2l2.4 2.3 4.6-5"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.6"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                      />
                    </svg>
                  {/if}
                </span>
              </button>
            {/each}
          </div>
        </div>
      {/each}
      <div class="fontrow">
        <label class="field">
          <span class="flabel">Font</span>
          <select
            value={font}
            onchange={(e) =>
              void app.setTerminalFont({ font: e.currentTarget.value })}
          >
            {#each fontChoices as f (f.id)}
              <option value={f.id} style:font-family={f.css}>
                {f.name}{available.has(f.id) ? "" : " (not installed)"}
              </option>
            {/each}
          </select>
        </label>
        <div class="field">
          <span class="flabel" id="fsize-label">Size</span>
          <div class="stepper" role="group" aria-labelledby="fsize-label">
            <button
              type="button"
              class="btn step"
              aria-label="Smaller"
              title="Smaller (⌘−)"
              disabled={size <= FONT_SIZE_MIN}
              onclick={() => app.bumpFontSize(-1)}
            >
              −
            </button>
            <span class="num" aria-live="polite">{size}</span>
            <button
              type="button"
              class="btn step"
              aria-label="Larger"
              title="Larger (⌘+)"
              disabled={size >= FONT_SIZE_MAX}
              onclick={() => app.bumpFontSize(1)}
            >
              +
            </button>
          </div>
        </div>
      </div>
      <p class="hint">
        Only fonts installed on this Mac are listed. ⌘0 resets the size.
      </p>
    </div>
  {/if}
</div>

<style>
  .anchor {
    flex: none;
  }
  .trigger {
    width: 28px;
    padding: 0;
    color: var(--text-2);
  }
  .trigger svg {
    display: block;
  }
  .trigger.active {
    background: var(--grey-150);
    color: var(--text-1);
  }
  .pop {
    position: absolute;
    left: 8px;
    bottom: calc(100% + 6px);
    z-index: 50;
    width: 540px;
    max-height: calc(100vh - 68px);
    overflow-y: auto;
    padding: 12px 12px 14px;
    border: 1px solid var(--border-strong);
    border-radius: 10px;
    background: var(--surface);
    box-shadow:
      0 12px 32px var(--shadow),
      0 2px 6px var(--shadow-near);
  }
  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    padding: 0 2px 4px;
  }
  .title {
    font-weight: 600;
    font-size: 13px;
  }
  .sub {
    color: var(--text-3);
    font-size: 11.5px;
  }
  h3 {
    margin: 8px 2px 6px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-3);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    padding: 4px 4px 5px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    color: var(--text-1);
    text-align: left;
    cursor: default;
  }
  .card:hover {
    border-color: var(--border-strong);
    background: var(--surface-2);
  }
  .card.current {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .card:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }
  .preview {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px 7px 7px;
    border-radius: 5px;
    /* Keeps a preview in the card's own colour distinguishable from it. */
    box-shadow: inset 0 0 0 1px var(--hover-tint);
    font-size: 10px;
    line-height: 13px;
    white-space: nowrap;
    overflow: hidden;
  }
  .line {
    overflow: hidden;
    text-overflow: clip;
  }
  .cursor {
    display: inline-block;
    width: 6px;
    height: 11px;
    margin-left: 2px;
    vertical-align: -2px;
  }
  .chips {
    display: flex;
    gap: 3px;
    margin-top: 3px;
  }
  .chip {
    width: 10px;
    height: 6px;
    border-radius: 2px;
  }
  .label {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 3px;
    font-size: 11.5px;
    font-weight: 500;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .check {
    flex: none;
    color: var(--accent);
  }
  .fontrow {
    display: flex;
    align-items: flex-end;
    gap: 12px;
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .fontrow label.field {
    flex: 1;
    min-width: 0;
  }
  .flabel {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-3);
  }
  select {
    height: 28px;
    padding: 0 8px;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text-1);
    font: inherit;
  }
  select:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }
  .stepper {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .step {
    width: 28px;
    height: 28px;
    padding: 0;
    font-size: 15px;
    line-height: 1;
  }
  .num {
    min-width: 26px;
    text-align: center;
    font-variant-numeric: tabular-nums;
    font-weight: 500;
  }
  .hint {
    margin: 8px 2px 0;
    font-size: 11px;
    color: var(--text-3);
  }
</style>
