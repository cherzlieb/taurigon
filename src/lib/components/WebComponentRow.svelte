<script>
  import { Play, Square, RotateCw, Trash2, ScrollText } from "@lucide/svelte";
  import StatusBadge from "#lib/components/StatusBadge.svelte";
  import PortEditor from "#lib/components/PortEditor.svelte";

  /**
   * Die Web-Komponente (Proxy oder PHP-FPM).
   * @type {import("#lib/stores/services").WebComponent}
   */
  export let comp;
  /** Port, der beim Proxy angezeigt/geändert wird (`null` = kein Port). */
  export let port = null;
  /** Läuft für diese Komponente gerade eine Aktion? */
  export let busy = false;
  /** Sind Aktionen gesperrt (andere Aktion/Port-Änderung läuft)? */
  export let locked = false;
  /** Ist eine Port-Änderung irgendwo aktiv (sperrt den Port-Editor)? */
  export let portLocked = false;
  /**
   * @type {(action: "start" | "stop" | "restart") => void}
   */
  export let onAction;
  /** @type {() => void} */
  export let onRemove;
  /** @type {() => void} */
  export let onLogs;
  /**
   * Speichert einen neuen Port (nur Proxy).
   * @type {(port: number) => Promise<string | null>}
   */
  export let onSave;
  /** HTTPS-Port des Proxys (`null` = nicht anzeigen). */
  export let httpsPort = null;
  /**
   * Speichert einen neuen HTTPS-Port (nur Proxy).
   * @type {(port: number) => Promise<string | null>}
   */
  export let onSaveHttps = async () => null;

  $: isRunning = comp.state === "running";
  $: notFound = comp.state === "not_found";
  $: usage =
    comp.id === "proxy"
      ? ""
      : comp.project_count === 0
        ? "Von keinem Projekt genutzt"
        : `${comp.project_count} ${comp.project_count === 1 ? "Projekt" : "Projekte"}`;
</script>

<li class="flex items-center justify-between gap-4 p-4">
  <div class="flex min-w-0 items-start gap-3">
    <div class="mt-1"><StatusBadge state={comp.state} dotOnly /></div>
    <div class="min-w-0">
      <p class="font-medium" class:text-gray-500={notFound}>
        {comp.name}
        <span
          class="ml-1 text-xs font-normal"
          class:text-status-running={isRunning}
          class:text-status-stopped={comp.state === "stopped"}
          class:text-status-unknown={notFound}
        >
          {#if isRunning}Läuft{:else if comp.state === "stopped"}Gestoppt{:else}Nicht erstellt{/if}
        </span>
      </p>
      {#if usage}
        <p class="text-xs text-gray-500">{usage}</p>
      {/if}
      {#if port !== null}
        <PortEditor
          id="port-web-{comp.id}"
          {port}
          caption={httpsPort !== null ? "HTTP-Port" : "Port"}
          label={comp.name}
          disabled={busy || portLocked}
          {onSave}
        />
      {/if}
      {#if httpsPort !== null}
        <PortEditor
          id="port-web-{comp.id}-https"
          port={httpsPort}
          caption="HTTPS-Port"
          label="{comp.name} (HTTPS)"
          disabled={busy || portLocked}
          onSave={onSaveHttps}
        />
      {/if}
    </div>
  </div>

  <div class="flex shrink-0 items-center gap-2">
    {#if busy}
      <span
        class="flex items-center gap-1.5 rounded-lg bg-gray-200 px-3 py-2
               text-sm font-medium text-gray-600 dark:bg-gray-800
               dark:text-gray-300"
        role="status"
      >
        <RotateCw size={15} class="animate-spin" /> Bitte warten …
      </span>
    {:else if isRunning}
      <button
        class="flex items-center gap-1.5 rounded-lg bg-status-stopped/10 px-3
               py-2 text-sm font-medium text-status-stopped transition
               hover:bg-status-stopped/20 disabled:opacity-50"
        on:click={() => onAction("stop")}
        disabled={locked}
      >
        <Square size={15} /> Stoppen
      </button>
      <button
        class="flex items-center justify-center rounded-lg bg-gray-200 px-3
               py-2 text-sm transition hover:bg-gray-300 disabled:opacity-50
               dark:bg-gray-800 dark:hover:bg-gray-700"
        on:click={() => onAction("restart")}
        disabled={locked}
        title="Neu starten"
        aria-label="{comp.name} neu starten"
      >
        <RotateCw size={15} />
      </button>
    {:else}
      <button
        class="flex items-center gap-1.5 rounded-lg bg-status-running/10 px-3
               py-2 text-sm font-medium text-status-running transition
               hover:bg-status-running/20 disabled:opacity-50"
        on:click={() => onAction("start")}
        disabled={locked}
      >
        <Play size={15} /> Starten
      </button>
    {/if}

    <button
      class="flex items-center justify-center rounded-lg bg-gray-200 px-3 py-2
             text-sm transition hover:bg-gray-300 disabled:opacity-40
             dark:bg-gray-800 dark:hover:bg-gray-700"
      on:click={onLogs}
      disabled={notFound}
      title={notFound ? "Container ist nicht erstellt" : "Logs anzeigen"}
      aria-label="Logs von {comp.name} anzeigen"
    >
      <ScrollText size={15} />
    </button>
    <button
      class="flex items-center justify-center rounded-lg bg-status-stopped/10
             px-3 py-2 text-sm text-status-stopped transition
             hover:bg-status-stopped/20 disabled:opacity-40"
      on:click={onRemove}
      disabled={notFound || busy || locked}
      aria-label="{comp.name} entfernen"
      title={notFound ? "Container ist nicht erstellt" : "Container entfernen"}
    >
      <Trash2 size={15} />
    </button>
  </div>
</li>
