<script>
  /**
   * Container-Zustand wie vom Backend geliefert.
   * @type {"running" | "stopped" | "not_found"}
   */
  export let state;
  /** Nur den Punkt zeigen (ohne Text). */
  export let dotOnly = false;
  /**
   * Eigene Beschriftungen je Zustand (z. B. „Dienst nicht gestartet“).
   * @type {Partial<Record<"running" | "stopped" | "not_found", string>>}
   */
  export let labels = {};

  const DEFAULT_LABELS = {
    running: "Läuft",
    stopped: "Gestoppt",
    not_found: "Nicht erstellt",
  };

  $: text = labels[state] ?? DEFAULT_LABELS[state] ?? DEFAULT_LABELS.not_found;
  $: isRunning = state === "running";
  $: isStopped = state === "stopped";
</script>

<span
  class="inline-flex shrink-0 items-center gap-1.5 text-xs font-medium"
  class:text-status-running={isRunning}
  class:text-status-stopped={isStopped}
  class:text-status-unknown={!isRunning && !isStopped}
  title={dotOnly ? text : undefined}
>
  <span
    class="h-2.5 w-2.5 rounded-full"
    class:bg-status-running={isRunning}
    class:bg-status-stopped={isStopped}
    class:bg-status-unknown={!isRunning && !isStopped}
    aria-hidden="true"
  ></span>
  {#if dotOnly}
    <span class="sr-only">{text}</span>
  {:else}
    {text}
  {/if}
</span>
