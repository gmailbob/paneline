<script lang="ts">
  import type { ConnStatus } from "$lib/api";

  let { status }: { status: ConnStatus } = $props();

  const labels: Record<ConnStatus, string> = {
    connecting: "Connecting",
    connected: "Connected",
    reconnecting: "Reconnecting",
    disconnected: "Disconnected",
    error: "Error",
  };
</script>

<span
  class="dot {status}"
  title={labels[status]}
  aria-label={labels[status]}
  role="img"
></span>

<style>
  .dot {
    display: inline-block;
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--grey-400);
  }
  .connected {
    background: var(--green);
  }
  .connecting,
  .reconnecting {
    background: var(--amber);
    animation: pulse 1.2s ease-in-out infinite;
  }
  .error {
    background: var(--red);
  }
  .disconnected {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--grey-400);
  }
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
</style>
