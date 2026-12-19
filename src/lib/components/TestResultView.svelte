<script lang="ts">
  import type { TestResult } from "$lib/api";

  let { result }: { result: TestResult } = $props();
</script>

{#if result.ok}
  <dl class="result ok">
    <dt>Latency</dt>
    <dd>{result.latencyMs != null ? `${result.latencyMs} ms` : "—"}</dd>
    <dt>OS</dt>
    <dd>{result.os ?? "—"}</dd>
    <dt>tmux</dt>
    <dd class:missing={!result.tmuxVersion}>{result.tmuxVersion ?? "not found — tmux 3.x is required"}</dd>
    <dt>claude</dt>
    <dd class:dim={!result.claudeVersion}>{result.claudeVersion ?? "not installed"}</dd>
  </dl>
{:else}
  <div class="fail">
    <div class="fail-title">Connection failed</div>
    <pre class="ssh-error">{result.error ?? "Unknown error"}</pre>
  </div>
{/if}

<style>
  .result {
    display: grid;
    grid-template-columns: 72px 1fr;
    gap: 6px 12px;
    margin: 0;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
    font-size: 13px;
  }
  dt {
    color: var(--text-3);
  }
  dd {
    margin: 0;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .missing {
    color: var(--red);
  }
  .dim {
    color: var(--text-3);
  }
  .fail-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--red);
    margin-bottom: 6px;
  }
  .ssh-error {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--red) 25%, var(--border));
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--red) 4%, white);
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 220px;
    overflow: auto;
    user-select: text;
  }
</style>
