<script>
  import { onMount } from "svelte";
  import { Play, Square, RotateCw, Trash2, Power } from "@lucide/svelte";
  import {
    services,
    statuses,
    busy,
    servicePortSaving,
    portChangeBusy,
    servicesLoading,
    servicesRefreshing,
    ensureServices,
    refreshAll,
    serviceAction,
    removeService,
    setServicePort,
    webComponents,
    webComponentBusy,
    proxyPortSaving,
    webStackLocked,
    webComponentsLoading,
    loadWebComponents,
    setProxyPort,
    removeWebComponent,
  } from "#lib/stores/services";
  import {
    webRunning,
    webBusy,
    proxyPort,
    loadWebStatus,
    loadProxyPort,
    startWeb,
    stopWeb,
  } from "#lib/stores/projects";
  import PortEditor from "#lib/components/PortEditor.svelte";

  /** Startet oder stoppt den gesamten Web-Stack und lädt die Komponenten neu. */
  async function toggleWeb() {
    if ($webStackLocked) return;
    await ($webRunning ? stopWeb() : startWeb());
    await loadWebComponents();
  }

  // Erstladung beim ersten Besuch, danach Cache + Hintergrund-Refresh.
  onMount(() => {
    ensureServices();
    loadWebComponents();
    loadWebStatus();
    loadProxyPort();
  });
</script>

<main class="mx-auto max-w-4xl px-8 py-8">
  <header class="mb-6 flex items-center justify-between">
    <div>
      <h1 class="text-2xl font-bold tracking-tight">Dienste</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Datenbanken, Caching-Dienste und Web-Stack verwalten
      </p>
    </div>
      <button
        class="flex items-center gap-2 rounded-lg bg-gray-200 px-3 py-1.5
              text-xs font-medium transition hover:bg-gray-300
              disabled:opacity-50 dark:bg-gray-800 dark:hover:bg-gray-700"
        on:click={refreshAll}
        disabled={$servicesRefreshing}
      >
        <RotateCw size={14} class={$servicesRefreshing ? "animate-spin" : ""} />
        {$servicesRefreshing ? "Aktualisiere …" : "Status aktualisieren"}
      </button>
  </header>

  {#if $servicesLoading && $services.length === 0}
    <div class="flex items-center gap-3 text-gray-500 dark:text-gray-400">
      <RotateCw size={20} class="animate-spin" />
      Dienste werden geladen …
    </div>
  {:else}
    <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
      {#each $services as svc (svc.id)}
        {@const status = $statuses[svc.id]}
        {@const state = status?.state ?? "not_found"}
        {@const isRunning = state === "running"}
        {@const isBusy = $busy[svc.id] ?? false}
        {@const locked = isBusy || ($servicePortSaving[svc.id] ?? false)}

        <div
          class="rounded-xl border border-gray-200 bg-white p-4
                dark:border-gray-800 dark:bg-gray-900"
        >
          <!-- Kopf: Name + Status-Indikator -->
          <div class="mb-3 flex items-start justify-between gap-2">
            <div class="min-w-0">
              <h3 class="font-semibold">{svc.name}</h3>
              <PortEditor
                id="port-{svc.id}"
                port={svc.host_port}
                label={svc.name}
                disabled={isBusy || $portChangeBusy}
                onSave={(port) => setServicePort(svc.id, port)}
              />
            </div>
            <span
              class="inline-flex shrink-0 items-center gap-1.5 text-xs font-medium"
              class:text-status-running={isRunning}
              class:text-status-stopped={state === "stopped"}
              class:text-status-unknown={state === "not_found"}
            >
              <span
                class="h-2.5 w-2.5 rounded-full"
                class:bg-status-running={isRunning}
                class:bg-status-stopped={state === "stopped"}
                class:bg-status-unknown={state === "not_found"}
              ></span>
              {#if isRunning}Läuft
              {:else if state === "stopped"}Gestoppt
              {:else}Nicht erstellt{/if}
            </span>
          </div>

          <!-- Aktions-Buttons -->
          <div class="flex gap-2">
            {#if isRunning}
              <button
                class="flex flex-1 items-center justify-center gap-1.5 rounded-lg
                      bg-status-stopped/10 px-3 py-2 text-sm font-medium
                      text-status-stopped transition hover:bg-status-stopped/20
                      disabled:opacity-50"
                on:click={() => serviceAction(svc.id, "stop")}
                disabled={locked}
              >
                <Square size={15} /> Stoppen
              </button>
              <button
                class="flex items-center justify-center rounded-lg
                      bg-gray-200 px-3 py-2 text-sm transition
                      hover:bg-gray-300 disabled:opacity-50
                      dark:bg-gray-800 dark:hover:bg-gray-700"
                on:click={() => serviceAction(svc.id, "restart")}
                disabled={locked}
                title="Neu starten"
              >
                <RotateCw size={15} class={isBusy ? "animate-spin" : ""} />
              </button>
            {:else}
              <button
                class="flex flex-1 items-center justify-center gap-1.5 rounded-lg
                      bg-status-running/10 px-3 py-2 text-sm font-medium
                      text-status-running transition hover:bg-status-running/20
                      disabled:opacity-50"
                on:click={() => serviceAction(svc.id, "start")}
                disabled={locked}
              >
                {#if isBusy}
                  <RotateCw size={15} class="animate-spin" /> Startet …
                {:else}
                  <Play size={15} /> Starten
                {/if}
              </button>

              {#if state === "stopped"}
                <button
                  class="flex items-center justify-center rounded-lg
                        bg-status-stopped/10 px-3 py-2 text-sm transition
                        hover:bg-status-stopped/20 text-status-stopped
                        disabled:opacity-50"
                  on:click={() => removeService(svc.id, svc.name)}
                  disabled={locked}
                  title="Container entfernen"
                >
                  <Trash2 size={15} />
                </button>
              {/if}
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}

  <!-- Web-Stack: Nginx-Proxy + PHP-FPM-Container -->
  <section class="mt-10" aria-labelledby="web-stack-title">
    <div class="mb-4 flex items-center justify-between gap-4">
      <div>
        <h2 id="web-stack-title" class="text-lg font-semibold">Web-Stack</h2>
        <p class="text-sm text-gray-500 dark:text-gray-400">
          Nginx-Proxy und PHP-FPM für die .localhost-Projekte
        </p>
      </div>
      {#if $webRunning}
        <button
          class="flex items-center gap-2 rounded-lg bg-status-stopped/10 px-3 py-2
                 text-sm font-medium text-status-stopped transition
                 hover:bg-status-stopped/20 disabled:opacity-50"
          on:click={toggleWeb}
          disabled={$webStackLocked}
        >
          <Power size={15} /> {$webBusy ? "Stoppt …" : "Web-Stack stoppen"}
        </button>
      {:else}
        <button
          class="flex items-center gap-2 rounded-lg bg-status-running/10 px-3 py-2
                 text-sm font-medium text-status-running transition
                 hover:bg-status-running/20 disabled:opacity-50"
          on:click={toggleWeb}
          disabled={$webStackLocked}
        >
          <Power size={15} /> {$webBusy ? "Startet …" : "Web-Stack starten"}
        </button>
      {/if}
    </div>

    {#if $webComponentsLoading && $webComponents.length === 0}
      <div class="flex items-center gap-3 text-gray-500 dark:text-gray-400">
        <RotateCw size={20} class="animate-spin" />
        Web-Stack wird geladen …
      </div>
    {:else}
      <ul
        class="divide-y divide-gray-200 rounded-xl border border-gray-200 bg-white
               dark:divide-gray-800 dark:border-gray-800 dark:bg-gray-900"
      >
        {#each $webComponents as comp (comp.id)}
          {@const isRunning = comp.state === "running"}
          {@const notFound = comp.state === "not_found"}
          {@const isRemoving = $webComponentBusy[comp.id] ?? false}
          {@const isBusy = isRemoving || $webBusy}
          {@const port = comp.id === "proxy" ? (comp.host_port ?? $proxyPort) : null}
          {@const removeLocked = isBusy || (comp.id === "proxy" && $proxyPortSaving)}

          <li class="flex items-start justify-between gap-4 p-4">
            <div class="flex min-w-0 items-start gap-3">
              <span
                class="mt-1.5 h-2.5 w-2.5 shrink-0 rounded-full"
                class:bg-status-running={isRunning}
                class:bg-status-stopped={comp.state === "stopped"}
                class:bg-status-unknown={notFound}
                aria-hidden="true"
              ></span>
              <div class="min-w-0">
                <p class="font-medium" class:text-gray-500={notFound}>
                  {comp.name}
                  <span
                    class="ml-1 text-xs font-normal"
                    class:text-status-running={isRunning}
                    class:text-status-stopped={comp.state === "stopped"}
                    class:text-status-unknown={notFound}
                  >
                    {#if isRunning}Läuft
                    {:else if comp.state === "stopped"}Gestoppt
                    {:else}Nicht erstellt{/if}
                  </span>
                </p>
                {#if port !== null}
                  <PortEditor
                    id="port-web-{comp.id}"
                    {port}
                    label={comp.name}
                    disabled={isBusy || $portChangeBusy}
                    onSave={setProxyPort}
                  />
                {/if}
              </div>
            </div>

            <button
              class="flex shrink-0 items-center justify-center rounded-lg
                     bg-status-stopped/10 px-3 py-2 text-sm text-status-stopped
                     transition hover:bg-status-stopped/20 disabled:opacity-50"
              on:click={() => removeWebComponent(comp.id, comp.name)}
              disabled={notFound || removeLocked}
              aria-label="{comp.name} entfernen"
              title={notFound ? "Container ist nicht erstellt" : "Container entfernen"}
            >
              {#if isRemoving}
                <RotateCw size={15} class="animate-spin" />
              {:else}
                <Trash2 size={15} />
              {/if}
            </button>
          </li>
        {:else}
          <li class="p-4 text-sm text-gray-500">
            Keine Web-Komponenten gefunden.
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</main>
