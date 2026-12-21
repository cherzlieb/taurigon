<script>
  import { onMount } from "svelte";
  import {
    Play,
    Square,
    RotateCw,
    Trash2,
    Power,
    ScrollText,
    KeyRound,
    ChevronDown,
  } from "@lucide/svelte";
  import {
    services,
    statuses,
    busy,
    bulkBusy,
    servicePortSaving,
    portChangeBusy,
    servicesLoading,
    servicesRefreshing,
    ensureServices,
    refreshAll,
    serviceAction,
    bulkServiceAction,
    removeService,
    setServicePort,
    webComponents,
    webComponentBusy,
    proxyPortSaving,
    webStackLocked,
    webComponentsLoading,
    loadWebComponents,
    setProxyPort,
    setProxyHttpsPort,
    removeWebComponent,
    webComponentAction,
  } from "#lib/stores/services";
  import {
    webRunning,
    webBusy,
    proxyPort,
    proxyHttpsPort,
    loadWebStatus,
    loadProxyPort,
    loadProxyHttpsPort,
    startWeb,
    stopWeb,
  } from "#lib/stores/projects";
  import {
    serviceCredentials,
    connectionString,
    SERVICE_HOST,
  } from "#lib/stores/credentials";
  import { DEFAULT_HTTPS_PORT } from "#lib/stores/ssl";
  import PortEditor from "#lib/components/PortEditor.svelte";
  import StatusBadge from "#lib/components/StatusBadge.svelte";
  import CopyButton from "#lib/components/CopyButton.svelte";
  import LogPanel from "#lib/components/LogPanel.svelte";
  import WebComponentRow from "#lib/components/WebComponentRow.svelte";

  /** Startet oder stoppt den gesamten Web-Stack und lädt die Komponenten neu. */
  async function toggleWeb() {
    if ($webStackLocked) return;
    await ($webRunning ? stopWeb() : startWeb());
    await loadWebComponents();
  }

  /** Container, dessen Logs gerade offen sind. */
  /** @type {{ id: string; title: string } | null} */
  let logTarget = null;

  /** Dienste, deren Zugangsdaten aufgeklappt sind. */
  /** @type {Record<string, boolean>} */
  let showCredentials = {};

  // Sinnvolle Aktionen für „Alle starten/stoppen“.
  $: anyServiceRunning = $services.some(
    (s) => $statuses[s.id]?.state === "running",
  );
  $: anyServiceNotRunning = $services.some(
    (s) => $statuses[s.id]?.state !== "running",
  );
  $: anyServiceBusy =
    Object.values($busy).some(Boolean) ||
    Object.values($servicePortSaving).some(Boolean);

  // Web-Stack: Komponenten, die man im Alltag braucht, vs. unbenutzte
  // PHP-Versionen ohne Container (einklappbar, damit die Liste ruhig bleibt).
  $: primaryComponents = $webComponents.filter(
    (c) => c.id === "proxy" || c.state !== "not_found" || c.project_count > 0,
  );
  $: otherComponents = $webComponents.filter(
    (c) => !primaryComponents.includes(c),
  );

  /**
   * Port, der bei einer Web-Komponente angezeigt wird (nur Proxy).
   * @param {import("#lib/stores/services").WebComponent} comp
   * @param {number | null} fallback
   */
  function portOf(comp, fallback) {
    return comp.id === "proxy" ? (comp.host_port ?? fallback) : null;
  }

  /**
   * HTTPS-Port beim Proxy (Standard, solange das Backend ihn nicht liefert).
   * @param {import("#lib/stores/services").WebComponent} comp
   * @param {number | null} known
   */
  function httpsPortOf(comp, known) {
    return comp.id === "proxy" ? (known ?? DEFAULT_HTTPS_PORT) : null;
  }

  /**
   * Sind Aktionen für eine Web-Komponente gesperrt?
   * @param {string} id
   * @param {boolean} stackBusy
   * @param {boolean} proxyPortBusy
   */
  function isLocked(id, stackBusy, proxyPortBusy) {
    return stackBusy || (id === "proxy" && proxyPortBusy);
  }

  // Erstladung beim ersten Besuch, danach Cache + Hintergrund-Refresh.
  onMount(() => {
    ensureServices();
    loadWebComponents();
    loadWebStatus();
    loadProxyPort();
    loadProxyHttpsPort();
  });
</script>

<main class="mx-auto max-w-4xl px-8 py-8">
  <header class="mb-6 flex items-center justify-between gap-3">
    <div>
      <h1 class="text-2xl font-bold tracking-tight">Dienste</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Datenbanken, Caching-Dienste und Web-Stack verwalten
      </p>
    </div>
    <div class="flex items-center gap-2">
      {#if anyServiceNotRunning}
        <button
          class="flex items-center gap-2 rounded-lg bg-status-running/10 px-3
                 py-1.5 text-xs font-medium text-status-running transition
                 hover:bg-status-running/20 disabled:opacity-50"
          on:click={() => bulkServiceAction("start")}
          disabled={$bulkBusy || anyServiceBusy}
        >
          <Play size={14} /> Alle starten
        </button>
      {/if}
      {#if anyServiceRunning}
        <button
          class="flex items-center gap-2 rounded-lg bg-status-stopped/10 px-3
                 py-1.5 text-xs font-medium text-status-stopped transition
                 hover:bg-status-stopped/20 disabled:opacity-50"
          on:click={() => bulkServiceAction("stop")}
          disabled={$bulkBusy || anyServiceBusy}
        >
          <Square size={14} /> Alle stoppen
        </button>
      {/if}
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
    </div>
  </header>

  {#if $servicesLoading && $services.length === 0}
    <div class="flex items-center gap-3 text-gray-500 dark:text-gray-400">
      <RotateCw size={20} class="animate-spin" />
      Dienste werden geladen …
    </div>
  {:else}
    <div class="grid items-start gap-4 sm:grid-cols-2 lg:grid-cols-3">
      {#each $services as svc (svc.id)}
        {@const status = $statuses[svc.id]}
        {@const state = status?.state ?? "not_found"}
        {@const isRunning = state === "running"}
        {@const isBusy = $busy[svc.id] ?? false}
        {@const locked = isBusy || ($servicePortSaving[svc.id] ?? false)}
        {@const creds = serviceCredentials(svc.id)}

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
            <StatusBadge {state} />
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
                aria-label="{svc.name} neu starten"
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
                  aria-label="{svc.name} entfernen"
                >
                  <Trash2 size={15} />
                </button>
              {/if}
            {/if}
            {#if state !== "not_found"}
              <button
                class="flex items-center justify-center rounded-lg bg-gray-200
                       px-3 py-2 text-sm transition hover:bg-gray-300
                       dark:bg-gray-800 dark:hover:bg-gray-700"
                on:click={() => (logTarget = { id: svc.id, title: svc.name })}
                title="Logs anzeigen"
                aria-label="Logs von {svc.name} anzeigen"
              >
                <ScrollText size={15} />
              </button>
            {/if}
          </div>

          <!-- Zugangsdaten (einklappbar) -->
          {#if creds}
            <button
              class="mt-3 flex w-full items-center gap-1.5 text-xs font-medium
                     text-gray-500 transition hover:text-gray-800
                     dark:hover:text-gray-200"
              on:click={() => (showCredentials[svc.id] = !showCredentials[svc.id])}
              aria-expanded={!!showCredentials[svc.id]}
            >
              <KeyRound size={13} /> Zugangsdaten
              <ChevronDown
                size={13}
                class="ml-auto transition {showCredentials[svc.id]
                  ? 'rotate-180'
                  : ''}"
              />
            </button>
            {#if showCredentials[svc.id]}
              {@const url = connectionString(svc.id, svc.host_port)}
              <dl
                class="mt-2 space-y-1 rounded-lg bg-gray-50 p-2 text-xs
                       dark:bg-gray-800/60"
              >
                {#each [["Host", SERVICE_HOST], ["Port", String(svc.host_port)], ...(creds.user ? [["Benutzer", creds.user], ["Passwort", creds.password]] : [])] as [label, value] (label)}
                  <div class="flex items-center justify-between gap-2">
                    <dt class="text-gray-500">{label}</dt>
                    <dd class="flex items-center gap-1 font-mono">
                      {value}
                      <CopyButton {value} {label} size={12} />
                    </dd>
                  </div>
                {/each}
                {#if url}
                  <div class="flex items-center justify-between gap-2">
                    <dt class="text-gray-500">URL</dt>
                    <dd class="flex min-w-0 items-center gap-1 font-mono">
                      <span class="truncate" title={url}>{url}</span>
                      <CopyButton value={url} label="Verbindungs-URL" size={12} />
                    </dd>
                  </div>
                {/if}
                {#if !creds.user}
                  <p class="text-gray-500">Keine Anmeldung nötig (nur lokal).</p>
                {/if}
              </dl>
            {/if}
          {/if}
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
        {#each primaryComponents as comp (comp.id)}
          <WebComponentRow
            {comp}
            port={portOf(comp, $proxyPort)}
            httpsPort={httpsPortOf(comp, $proxyHttpsPort)}
            onSaveHttps={setProxyHttpsPort}
            busy={$webComponentBusy[comp.id] ?? false}
            locked={isLocked(comp.id, $webBusy, $proxyPortSaving)}
            portLocked={$portChangeBusy}
            onAction={(action) => webComponentAction(comp.id, action)}
            onRemove={() => removeWebComponent(comp.id, comp.name)}
            onLogs={() => (logTarget = { id: comp.id, title: comp.name })}
            onSave={setProxyPort}
          />
        {:else}
          <li class="p-4 text-sm text-gray-500">
            Keine Web-Komponenten gefunden.
          </li>
        {/each}
      </ul>

      {#if otherComponents.length > 0}
        <details class="group mt-3">
          <summary
            class="flex cursor-pointer list-none items-center gap-1.5 text-sm
                   text-gray-500 transition hover:text-gray-800
                   dark:hover:text-gray-200"
          >
            <ChevronDown
              size={15}
              class="-rotate-90 transition group-open:rotate-0"
            />
            Weitere PHP-Versionen ({otherComponents.length})
            <span class="text-xs">– von keinem Projekt genutzt</span>
          </summary>
          <ul
            class="mt-2 divide-y divide-gray-200 rounded-xl border
                   border-gray-200 bg-white dark:divide-gray-800
                   dark:border-gray-800 dark:bg-gray-900"
          >
            {#each otherComponents as comp (comp.id)}
              <WebComponentRow
                {comp}
                busy={$webComponentBusy[comp.id] ?? false}
                locked={isLocked(comp.id, $webBusy, $proxyPortSaving)}
                portLocked={$portChangeBusy}
                onAction={(action) => webComponentAction(comp.id, action)}
                onRemove={() => removeWebComponent(comp.id, comp.name)}
                onLogs={() => (logTarget = { id: comp.id, title: comp.name })}
                onSave={setProxyPort}
              />
            {/each}
          </ul>
        </details>
      {/if}
    {/if}
  </section>
</main>

<LogPanel bind:target={logTarget} />
