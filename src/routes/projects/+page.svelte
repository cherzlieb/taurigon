<script>
  import { onMount } from "svelte";
  import {
    FolderGit2,
    Plus,
    CodeXml,
    Trash2,
    Globe,
    ExternalLink,
    Power,
    SquareTerminal,
    X,
    TriangleAlert,
    FolderOpen,
    Search,
    Pencil,
    RotateCw,
    Lock,
    LockOpen,
    Blocks,
  } from "@lucide/svelte";
  import {
    projects,
    projectsLoading,
    ensureProjects,
    phpVersions,
    phpVersionsLoading,
    loadPhpVersions,
    createProject,
    deleteProject,
    deleteProjects,
    openInEditor,
    openProjectFolder,
    updateProjectPhp,
    filterProjects,
    webRunning,
    webBusy,
    proxyPort,
    proxyHttpsPort,
    loadWebStatus,
    loadProxyPort,
    loadProxyHttpsPort,
    startWeb,
    stopWeb,
    openProject,
    openContainerShell,
    isProjectOnline,
  } from "#lib/stores/projects";
  import {
    webStackLocked,
    webComponents,
    loadWebComponents,
  } from "#lib/stores/services";
  import {
    sslStatus,
    ensureSslStatus,
    sslState,
    httpsBlockedReason,
    httpsTrustHint,
    httpsBusy,
    setProjectHttps,
    projectUrl,
    replaceProject,
    DEFAULT_HTTPS_PORT,
  } from "#lib/stores/ssl";
  import {
    editorCommand,
    defaultProjectType,
    defaultPhpVersion,
  } from "#lib/stores/settings";
  import {
    phpVersionOptions,
    findPhpVersion,
    defaultPhpVersion as defaultPhpVersionOf,
    deprecationNotice,
    projectPhpStatus,
  } from "#lib/stores/php";
  import Select from "#lib/components/Select.svelte";
  import StatusBadge from "#lib/components/StatusBadge.svelte";
  import CopyButton from "#lib/components/CopyButton.svelte";
  import EmptyState from "#lib/components/EmptyState.svelte";
  import PhpEnvDialog from "#lib/components/PhpEnvDialog.svelte";
  import { hasCustomPhpEnv } from "#lib/stores/phpEnv";

  // Formular-State
  let name = "";
  /** @type {"php" | "static"} */
  let projectType = $defaultProjectType;
  /** Gewählte PHP-Version ("" = noch keine, z. B. solange die Liste lädt). */
  let phpVersion = "";
  let creating = false;
  /** @type {string | null} */
  let formError = null;
  /** Ist das „Neues Projekt“-Formular aufgeklappt? */
  let formOpen = false;
  /** Wurde die Vorauswahl „Formular offen bei leerer Liste“ schon angewendet? */
  let autoOpened = false;

  // Bei leerer Projektliste das Formular einmalig aufklappen.
  $: if (!autoOpened && !$projectsLoading && $projects.length === 0) {
    formOpen = true;
    autoOpened = true;
  }

  // Vorauswahl setzen, sobald die Versionen geladen sind. Eine Wahl des
  // Nutzers bleibt erhalten, solange es die Version noch gibt.
  $: if ($phpVersions.length > 0 && !findPhpVersion($phpVersions, phpVersion)) {
    phpVersion =
      (findPhpVersion($phpVersions, $defaultPhpVersion)
        ? $defaultPhpVersion
        : defaultPhpVersionOf($phpVersions)) ?? "";
  }

  // Ohne PHP-Versionen lässt sich nur ein statisches Projekt anlegen.
  $: phpUnavailable = projectType === "php" && $phpVersions.length === 0;

  // Hinweis zur gewählten Version (nur bei veralteten Versionen).
  $: phpNotice =
    projectType === "php"
      ? deprecationNotice(findPhpVersion($phpVersions, phpVersion))
      : null;

  // Fehler automatisch löschen, sobald der Nutzer etwas eintippt.
  $: if (name.trim()) formError = null;

  /** Fokussiert ein Element beim Einblenden (Svelte-Action). */
  /** @param {HTMLElement} node */
  function focusOnMount(node) {
    node.focus();
  }

  function toggleForm() {
    formOpen = !formOpen;
    formError = null;
  }

  async function handleCreate() {
    formError = null;
    if (!name.trim()) {
      formError = "Bitte einen Projektnamen eingeben.";
      return;
    }
    // Ohne PHP-Version nicht anlegen; der Hinweis darunter erklärt den Grund.
    if (projectType === "php" && !phpVersion) return;
    creating = true;
    try {
      await createProject(
        name,
        projectType,
        projectType === "php" ? phpVersion : null,
      );
      // Der neue Container entsteht erst nach dem Laden der Projektliste.
      loadWebComponents();
      name = ""; // Formular zurücksetzen
      formOpen = false;
    } catch (e) {
      formError = String(e);
    } finally {
      creating = false;
    }
  }

  // ---- Suche ---------------------------------------------------------------

  let query = "";
  $: visibleProjects = filterProjects($projects, query);
  // Das Suchfeld lohnt sich erst bei mehreren Projekten.
  $: showSearch = $projects.length > 3;

  // ---- Mehrfachauswahl (zum gemeinsamen Löschen) ---------------------------

  /** Ausgewählte Projekt-IDs. */
  /** @type {Record<number, boolean>} */
  let selected = {};
  // Nur sichtbare Projekte zählen: Was der Filter ausblendet, wird nie
  // versehentlich mitgelöscht.
  $: selectedProjects = visibleProjects.filter((p) => selected[p.id]);
  $: allSelected =
    visibleProjects.length > 0 &&
    selectedProjects.length === visibleProjects.length;
  let deletingSelected = false;

  function toggleAll() {
    const next = { ...selected };
    for (const p of visibleProjects) next[p.id] = !allSelected;
    selected = next;
  }

  async function deleteSelected() {
    deletingSelected = true;
    try {
      if (await deleteProjects(selectedProjects)) selected = {};
    } finally {
      deletingSelected = false;
    }
  }

  // ---- PHP-Version eines Projekts ändern -----------------------------------

  /** ID des Projekts, dessen PHP-Version gerade bearbeitet wird. */
  /** @type {number | null} */
  let editingPhpId = null;
  /** ID des Projekts, dessen Version gerade gespeichert wird. */
  /** @type {number | null} */
  let savingPhpId = null;

  /**
   * @param {number} id
   * @param {string} version
   */
  async function changePhp(id, version) {
    editingPhpId = null;
    // Dieselbe Version nochmal gewählt: nichts zu tun.
    if ($projects.find((p) => p.id === id)?.php_version === version) return;
    savingPhpId = id;
    try {
      await updateProjectPhp(id, version);
    } finally {
      savingPhpId = null;
    }
  }

  // ---- Laufzeitstatus je Projekt ------------------------------------------

  // Neu abfragen, wenn sich Projekte oder der Webserver geändert haben
  // (nicht mitten im Start/Stopp).
  $: refreshStates($projects, $webRunning, $webBusy);

  /**
   * @param {unknown} _projects
   * @param {boolean} _running
   * @param {boolean} busy
   */
  function refreshStates(_projects, _running, busy) {
    if (!busy) loadWebComponents();
  }

  // ---- PHP-Umgebung eines Projekts -----------------------------------------

  /** ID des Projekts, dessen PHP-Umgebung geöffnet ist. */
  /** @type {number | null} */
  let envId = null;
  $: envProject = $projects.find((p) => p.id === envId);

  // ---- HTTPS pro Projekt -----------------------------------------------------

  $: ssl = sslState($sslStatus);
  /** Hinweis, warum HTTPS gerade nicht aktiviert werden kann (nach Klick). */
  /** @type {string | null} */
  let httpsHint = null;

  /** @param {import("#lib/stores/projects").Project} project */
  async function toggleHttps(project) {
    const enable = !project.https;
    if (enable) {
      const reason = httpsBlockedReason(ssl);
      if (reason) {
        httpsHint = reason;
        return;
      }
    }
    httpsHint = enable ? httpsTrustHint(ssl) : null;
    const updated = await setProjectHttps(project.name, enable);
    if (updated) {
      projects.update((list) => replaceProject(list, updated));
      if (updated.https) loadProxyHttpsPort();
    }
  }

  /**
   * URL eines Projekts für Anzeige/Kopieren.
   * @param {import("#lib/stores/projects").Project} project
   * @param {number | null} httpPort
   * @param {number | null} httpsPort
   */
  function urlOf(project, httpPort, httpsPort) {
    return project.https
      ? projectUrl(project.domain, { https: true, port: httpsPort ?? DEFAULT_HTTPS_PORT })
      : projectUrl(project.domain, { port: httpPort });
  }

  // Options für die Dropdowns (Label/Value-Paare).
  const typeOptions = [
    { value: "php", label: "PHP" },
    { value: "static", label: "Statisch (HTML)" },
  ];
  $: phpOptions = phpVersionOptions($phpVersions);

  onMount(async () => {
    await Promise.all([ensureProjects(), loadPhpVersions()]);
    await Promise.all([
      loadWebStatus(),
      loadProxyPort(),
      loadProxyHttpsPort(),
      ensureSslStatus(),
    ]);
  });
</script>

<main class="mx-auto max-w-4xl px-8 py-8">
  <header class="mb-6 flex items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold tracking-tight">Projekte</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Web-Projekte mit .localhost-Domains verwalten
        {#if $projects.length > 0}
          · {$projects.length}
          {$projects.length === 1 ? "Projekt" : "Projekte"}
        {/if}
      </p>
    </div>

    <div class="flex shrink-0 items-center gap-2">
      <!-- Web-Server-Status (kompakt) -->
      <div
        class="flex items-center gap-3 rounded-lg border border-gray-200
               bg-white py-1 pr-1 pl-3 dark:border-gray-800 dark:bg-gray-900"
      >
        <StatusBadge
          state={$webRunning ? "running" : "stopped"}
          labels={{ running: "Webserver läuft", stopped: "Webserver gestoppt" }}
        />
        {#if $proxyPort}
          <span class="text-xs text-gray-500">:{$proxyPort}</span>
        {/if}
        {#if $webRunning}
          <button
            class="flex items-center gap-1.5 rounded-md bg-status-stopped/10
                   px-2.5 py-1.5 text-xs font-medium text-status-stopped
                   transition hover:bg-status-stopped/20 disabled:opacity-50"
            on:click={stopWeb}
            disabled={$webStackLocked}
          >
            <Power size={13} /> {$webBusy ? "Stoppt …" : "Stoppen"}
          </button>
        {:else}
          <button
            class="flex items-center gap-1.5 rounded-md bg-status-running/10
                   px-2.5 py-1.5 text-xs font-medium text-status-running
                   transition hover:bg-status-running/20 disabled:opacity-50"
            on:click={startWeb}
            disabled={$webStackLocked}
          >
            <Power size={13} /> {$webBusy ? "Startet …" : "Starten"}
          </button>
        {/if}
      </div>

      <button
        class="flex items-center gap-2 rounded-lg bg-accent-600 px-3 py-2
               text-sm font-medium text-white transition hover:bg-accent-500"
        on:click={toggleForm}
        aria-expanded={formOpen}
      >
        {#if formOpen}
          <X size={16} /> Abbrechen
        {:else}
          <Plus size={16} /> Neues Projekt
        {/if}
      </button>
    </div>
  </header>

  <!-- Neues Projekt anlegen (einklappbar) -->
  {#if formOpen}
    <form
      class="mb-8 rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
      on:submit|preventDefault={handleCreate}
    >
      <h2 class="mb-4 font-semibold">Neues Projekt</h2>

      <div class="flex flex-wrap items-end gap-3">
        <!-- Name -->
        <div class="flex-1 min-w-[200px]">
          <label
            for="project-name"
            class="mb-1 block text-xs font-medium text-gray-500"
          >
            Projektname
          </label>
          <input
            id="project-name"
            type="text"
            bind:value={name}
            placeholder="myapp"
            autocomplete="off"
            spellcheck="false"
            use:focusOnMount
            on:keydown={(e) => e.key === "Escape" && toggleForm()}
            class="h-10 w-full rounded-lg border border-gray-300 bg-white px-3
                   text-sm outline-hidden transition focus:border-accent-500
                   dark:border-gray-700 dark:bg-gray-800"
          />
        </div>

        <!-- Typ -->
        <div>
          <label
            for="project-type"
            class="mb-1 block text-xs font-medium text-gray-500"
          >
            Typ
          </label>
          <div class="w-44">
            <Select
              id="project-type"
              options={typeOptions}
              bind:value={projectType}
            />
          </div>
        </div>

        <!-- PHP-Version (nur bei PHP) -->
        {#if projectType === "php"}
          <div>
            {#if $phpVersions.length > 0}
              <label
                for="php-version"
                class="mb-1 block text-xs font-medium text-gray-500"
              >
                PHP-Version
              </label>
              <div class="w-48">
                <Select
                  id="php-version"
                  options={phpOptions}
                  bind:value={phpVersion}
                />
              </div>
            {:else}
              <p class="mb-1 text-xs font-medium text-gray-500">PHP-Version</p>
              <p
                class="flex h-10 items-center text-sm text-gray-500 dark:text-gray-400"
              >
                {$phpVersionsLoading ? "Wird geladen …" : "Nicht verfügbar"}
              </p>
            {/if}
          </div>
        {/if}

        <!-- Anlegen -->
        <button
          type="submit"
          class="flex h-10 items-center gap-2 rounded-lg bg-accent-600 px-4
                 text-sm font-medium text-white transition hover:bg-accent-500
                 disabled:opacity-50"
          disabled={creating || phpUnavailable}
        >
          <Plus size={16} />
          {creating ? "Erstelle …" : "Anlegen"}
        </button>
      </div>

      <!-- Domain-Vorschau + Fehler in eigener Zeile (kein Springen des Layouts) -->
      <div class="mt-2 min-h-[1.25rem] space-y-1 text-xs">
        {#if formError}
          <p class="text-status-stopped">{formError}</p>
        {:else if name.trim()}
          <p class="text-gray-500">
            → {name.trim().toLowerCase()}.localhost
          </p>
        {/if}
        {#if phpUnavailable && !$phpVersionsLoading}
          <p class="text-status-stopped" role="status">
            Die PHP-Versionen konnten nicht geladen werden. PHP-Projekte lassen
            sich gerade nicht anlegen, statische Projekte schon.
          </p>
        {:else if phpNotice}
          <p
            class="flex items-center gap-1.5 text-amber-700 dark:text-amber-400"
            role="status"
          >
            <TriangleAlert size={13} class="shrink-0" aria-hidden="true" />
            {phpNotice}
          </p>
        {/if}
      </div>
    </form>
  {/if}

  <!-- Suche -->
  {#if showSearch}
    <div class="relative mb-3">
      <Search
        size={15}
        class="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-gray-400"
      />
      <input
        type="search"
        bind:value={query}
        placeholder="Projekte durchsuchen …"
        aria-label="Projekte durchsuchen"
        class="h-10 w-full rounded-lg border border-gray-300 bg-white pr-3
               pl-9 text-sm outline-hidden focus:border-accent-500
               dark:border-gray-700 dark:bg-gray-800"
      />
    </div>
  {/if}

  <!-- Hinweis: HTTPS nicht verfügbar (erscheint nach Klick auf http/https) -->
  {#if httpsHint}
    <div
      class="mb-3 flex items-start justify-between gap-3 rounded-lg border
             border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900
             dark:border-amber-500/40 dark:bg-amber-500/10 dark:text-amber-200"
      role="status"
    >
      <p class="flex items-start gap-2">
        <TriangleAlert size={15} class="mt-0.5 shrink-0" aria-hidden="true" />
        <span>
          {httpsHint}
          <a href="/settings#https" class="font-medium underline">
            Zu den Einstellungen
          </a>
        </span>
      </p>
      <button
        class="shrink-0 rounded-sm p-0.5 opacity-70 transition hover:opacity-100"
        on:click={() => (httpsHint = null)}
        aria-label="Hinweis schließen"
      >
        <X size={14} />
      </button>
    </div>
  {/if}

  <!-- Projektliste -->
  {#if $projectsLoading && $projects.length === 0}
    <p class="text-gray-500">Projekte werden geladen …</p>
  {:else if $projects.length === 0}
    <EmptyState
      title="Noch keine Projekte"
      text="Lege dein erstes Projekt an – es ist danach unter <name>.localhost erreichbar."
    >
      <svelte:fragment slot="icon"><FolderGit2 size={40} /></svelte:fragment>
      {#if !formOpen}
        <button
          class="flex items-center gap-2 rounded-lg bg-accent-600 px-4 py-2
                 text-sm font-medium text-white transition hover:bg-accent-500"
          on:click={toggleForm}
        >
          <Plus size={16} /> Neues Projekt
        </button>
      {/if}
    </EmptyState>
  {:else if visibleProjects.length === 0}
    <EmptyState compact title="Keine Treffer" text="Kein Projekt passt zu „{query}“." />
  {:else}
    <!-- Auswahl-Leiste (ab zwei Projekten) -->
    {#if $projects.length > 1}
      <div class="mb-3 flex h-9 items-center justify-between gap-3 px-1">
        <label class="flex cursor-pointer items-center gap-2 text-sm text-gray-500">
          <input
            type="checkbox"
            class="h-4 w-4 cursor-pointer accent-accent-600"
            checked={allSelected}
            indeterminate={selectedProjects.length > 0 && !allSelected}
            on:change={toggleAll}
          />
          {selectedProjects.length > 0
            ? `${selectedProjects.length} ausgewählt`
            : "Alle auswählen"}
        </label>
        {#if selectedProjects.length > 0}
          <button
            class="flex items-center gap-1.5 rounded-lg bg-status-stopped/10
                   px-3 py-1.5 text-sm font-medium text-status-stopped
                   transition hover:bg-status-stopped/20 disabled:opacity-50"
            on:click={deleteSelected}
            disabled={deletingSelected}
          >
            <Trash2 size={15} />
            {selectedProjects.length}
            {selectedProjects.length === 1 ? "Projekt" : "Projekte"} löschen
          </button>
        {/if}
      </div>
    {/if}

    <div class="space-y-3">
      {#each visibleProjects as project (project.id)}
        {@const online = isProjectOnline(project, $webRunning, $webComponents)}
        {@const phpStatus =
          project.project_type === "php"
            ? projectPhpStatus($phpVersions, project.php_version)
            : null}
        <div
          class="flex items-center justify-between gap-4 rounded-xl border bg-white
                 p-4 dark:bg-gray-900
                 {selected[project.id]
            ? 'border-accent-500'
            : 'border-gray-200 dark:border-gray-800'}"
        >
          <div class="flex min-w-0 items-center gap-3">
            {#if $projects.length > 1}
              <input
                type="checkbox"
                class="h-4 w-4 shrink-0 cursor-pointer accent-accent-600"
                bind:checked={selected[project.id]}
                aria-label="Projekt {project.name} auswählen"
              />
            {/if}
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg
                     {online
                ? 'bg-status-running/10 text-status-running'
                : 'bg-gray-100 text-gray-400 dark:bg-gray-800'}"
              title={online ? "Läuft" : "Läuft nicht"}
            >
              <Globe size={20} aria-hidden="true" />
              <span class="sr-only">{online ? "Läuft" : "Läuft nicht"}</span>
            </div>
            <div class="min-w-0">
              <div class="mb-0.5 flex min-w-0 flex-wrap items-center gap-x-2">
                <p class="truncate font-semibold">{project.name}</p>
                <span class="flex items-center gap-1 text-xs text-gray-500">
                  {project.domain}
                  <CopyButton
                    value={urlOf(project, $proxyPort, $proxyHttpsPort)}
                    label="URL"
                    size={12}
                  />
                </span>
              </div>
              <div class="flex flex-wrap items-center gap-2 text-xs text-gray-500">
                <button
                  class="flex items-center gap-1 rounded-sm px-1.5 py-0.5 font-medium
                         transition disabled:opacity-60
                         {project.https
                    ? 'bg-status-running/10 text-status-running hover:bg-status-running/20'
                    : 'bg-gray-100 hover:bg-gray-200 dark:bg-gray-800 dark:hover:bg-gray-700'}"
                  on:click={() => toggleHttps(project)}
                  disabled={$httpsBusy[project.name]}
                  aria-pressed={!!project.https}
                  title={project.https
                    ? `HTTPS aktiv (Port ${$proxyHttpsPort ?? DEFAULT_HTTPS_PORT}) – klicken für HTTP`
                    : (httpsBlockedReason(ssl) ?? httpsTrustHint(ssl) ?? "Klicken für HTTPS")}
                  aria-label="HTTPS für {project.name}"
                >
                  {#if $httpsBusy[project.name]}
                    <RotateCw size={11} class="animate-spin" aria-hidden="true" />
                  {:else if project.https}
                    <Lock size={11} aria-hidden="true" />
                  {:else}
                    <LockOpen size={11} aria-hidden="true" />
                  {/if}
                  {project.https ? "https" : "http"}
                </button>

                {#if project.project_type === "php"}
                  {#if editingPhpId === project.id}
                    <div class="w-48">
                      <Select
                        options={phpOptions}
                        value={project.php_version ?? ""}
                        onChange={(v) => changePhp(project.id, v)}
                      />
                    </div>
                    <button
                      class="rounded-sm p-1 text-gray-400 hover:bg-gray-100
                             dark:hover:bg-gray-800"
                      on:click={() => (editingPhpId = null)}
                      aria-label="Abbrechen"
                    >
                      <X size={14} />
                    </button>
                  {:else}
                    <button
                      class="group flex items-center gap-1 rounded-sm bg-gray-100
                             px-1.5 py-0.5 transition hover:bg-gray-200
                             disabled:opacity-60 dark:bg-gray-800
                             dark:hover:bg-gray-700"
                      on:click={() => (editingPhpId = project.id)}
                      disabled={savingPhpId !== null || $phpVersions.length === 0}
                      title="PHP-Version ändern"
                      aria-label="PHP-Version {project.php_version} ändern"
                    >
                      PHP {project.php_version}
                      {#if savingPhpId === project.id}
                        <RotateCw size={11} class="animate-spin" />
                      {:else}
                        <Pencil
                          size={11}
                          class="opacity-50 transition group-hover:opacity-100"
                        />
                      {/if}
                    </button>
                  {/if}
                {:else}
                  <span
                    class="rounded-sm bg-gray-100 px-1.5 py-0.5 dark:bg-gray-800"
                  >
                    Statisch
                  </span>
                {/if}
                {#if project.project_type === "php"}
                  <button
                    class="flex items-center gap-1 rounded-sm bg-gray-100 px-1.5
                           py-0.5 transition hover:bg-gray-200
                           dark:bg-gray-800 dark:hover:bg-gray-700"
                    on:click={() => openContainerShell(project)}
                    title="Terminal im PHP-Container (composer, npm, wp …)"
                    aria-label="Terminal im PHP-Container von {project.name} öffnen"
                  >
                    <SquareTerminal size={11} aria-hidden="true" /> Container
                  </button>
                {/if}
                {#if phpStatus}
                  <span
                    class="rounded-sm px-1.5 py-0.5
                           {phpStatus.kind === 'unsupported'
                      ? 'bg-red-100 text-red-800 dark:bg-red-500/15 dark:text-red-300'
                      : 'bg-amber-100 text-amber-800 dark:bg-amber-500/15 dark:text-amber-300'}"
                    title={phpStatus.notice}
                  >
                    {phpStatus.label}
                    <span class="sr-only">– {phpStatus.notice}</span>
                  </span>
                {/if}
              </div>
            </div>
          </div>

          <div class="flex shrink-0 gap-2">
            <button
              class="flex items-center gap-1.5 rounded-lg bg-accent-600 px-3 py-2
                     text-sm font-medium text-white transition
                     hover:bg-accent-500"
              on:click={() => openProject(project.domain, !!project.https)}
              title={project.https ? "Im Browser öffnen (HTTPS)" : "Im Browser öffnen"}
            >
              <ExternalLink size={15} /> Öffnen
            </button>
            {#if project.project_type === "php"}
              <button
                class="flex items-center gap-1.5 rounded-lg px-3 py-2 text-sm
                       font-medium transition
                       {hasCustomPhpEnv(project)
                  ? 'bg-accent-600/10 text-accent-600 hover:bg-accent-600/20'
                  : 'bg-gray-200 hover:bg-gray-300 dark:bg-gray-800 dark:hover:bg-gray-700'}"
                on:click={() => (envId = project.id)}
                title="PHP-Umgebung (Tools)"
                aria-label="PHP-Umgebung von {project.name}"
              >
                <Blocks size={15} />
              </button>
            {/if}
            <button
              class="flex items-center gap-1.5 rounded-lg bg-gray-200 px-3 py-2
                     text-sm font-medium transition hover:bg-gray-300
                     dark:bg-gray-800 dark:hover:bg-gray-700"
              on:click={() => openInEditor(project.path, $editorCommand)}
              title="Im Editor öffnen"
              aria-label="{project.name} im Editor öffnen"
            >
              <CodeXml size={15} />
            </button>
            <button
              class="flex items-center gap-1.5 rounded-lg bg-gray-200 px-3 py-2
                     text-sm font-medium transition hover:bg-gray-300
                     dark:bg-gray-800 dark:hover:bg-gray-700"
              on:click={() => openProjectFolder(project.id)}
              title="Ordner öffnen"
              aria-label="Ordner von {project.name} öffnen"
            >
              <FolderOpen size={15} />
            </button>
            <button
              class="flex items-center justify-center rounded-lg
                     bg-status-stopped/10 px-3 py-2 text-status-stopped
                     transition hover:bg-status-stopped/20"
              on:click={() => deleteProject(project.id, project.name)}
              title="Projekt löschen"
              aria-label="Projekt {project.name} löschen"
            >
              <Trash2 size={15} />
            </button>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</main>

{#if envProject}
  {#key envProject.id}
    <PhpEnvDialog project={envProject} onClose={() => (envId = null)} />
  {/key}
{/if}
