<script>
  import { onMount } from "svelte";
  import {
    Database,
    Plus,
    Trash2,
    RotateCw,
    UserPlus,
    X,
    Play,
    Eye,
    EyeOff,
    Dices,
    Link,
  } from "@lucide/svelte";
  import StatusBadge from "#lib/components/StatusBadge.svelte";
  import CopyButton from "#lib/components/CopyButton.svelte";
  import EmptyState from "#lib/components/EmptyState.svelte";
  import {
    databases,
    dbAvailable,
    dbLoadingKind,
    dbLoaded,
    dbError as dbLoadError,
    DB_KINDS,
    ensureDatabases,
    loadDatabases,
    loadEngine,
    createDatabase,
    dropDatabase,
    createDbUser,
    connectionUrl,
    generatePassword,
  } from "#lib/stores/databases";
  import {
    services,
    busy as serviceBusy,
    ensureServices,
    serviceAction,
  } from "#lib/stores/services";
  import { toast } from "#lib/stores/toast";

  /** @typedef {import("#lib/stores/databases").DbKind} DbKind */

  /** @type {Record<DbKind, string>} */
  const ENGINE_NAMES = { mariadb: "MariaDB", postgres: "PostgreSQL" };

  // ---- Neue Datenbank (inline je Engine) -----------------------------------

  /** @type {Record<DbKind, boolean>} */
  let formOpen = { mariadb: false, postgres: false };
  /** @type {Record<DbKind, string>} */
  let newName = { mariadb: "", postgres: "" };
  /** @type {Record<DbKind, boolean>} */
  let creating = { mariadb: false, postgres: false };
  /** @type {Record<DbKind, string | null>} */
  let createError = { mariadb: null, postgres: null };

  /** Fokussiert ein Element beim Einblenden (Svelte-Action). */
  /** @param {HTMLElement} node */
  function focusOnMount(node) {
    node.focus();
  }

  /** @param {DbKind} kind */
  function openForm(kind) {
    formOpen[kind] = true;
    newName[kind] = "";
    createError[kind] = null;
  }

  /** @param {DbKind} kind */
  function closeForm(kind) {
    formOpen[kind] = false;
    createError[kind] = null;
  }

  /** @param {DbKind} kind */
  async function handleCreate(kind) {
    const name = newName[kind].trim();
    if (!name) {
      createError[kind] = "Bitte einen Namen eingeben.";
      return;
    }
    creating[kind] = true;
    createError[kind] = null;
    try {
      await createDatabase(kind, name);
      toast.success(`Datenbank „${name}“ angelegt.`);
      closeForm(kind);
    } catch (e) {
      createError[kind] = String(e);
    } finally {
      creating[kind] = false;
    }
  }

  // ---- Dienst starten (aus dem Leerzustand) --------------------------------

  /**
   * Startet den Dienst und wartet, bis er Datenbankabfragen beantwortet.
   * @param {DbKind} kind
   */
  async function startEngine(kind) {
    await serviceAction(kind, "start");
    // Der Container braucht einige Sekunden, bis er Abfragen annimmt.
    for (let i = 0; i < 10; i++) {
      await loadEngine(kind);
      if ($dbAvailable[kind] && !$dbLoadError[kind]) return;
      await new Promise((r) => setTimeout(r, 1500));
    }
  }

  /**
   * Host-Port eines Dienstes (null, solange die Dienste nicht geladen sind).
   * @param {import("#lib/stores/services").ServiceInfo[]} list
   * @param {DbKind} kind
   */
  function portOf(list, kind) {
    return list.find((s) => s.id === kind)?.host_port ?? null;
  }

  // ---- Benutzer-Dialog -----------------------------------------------------

  /** @type {{ kind: DbKind; database: string } | null} */
  let userDialog = null;
  let userName = "";
  let userPass = "";
  let showPass = false;
  let creatingUser = false;
  /** @type {string | null} */
  let userError = null;
  let userSuccess = false;

  /**
   * @param {DbKind} kind
   * @param {string} database
   */
  function openUserDialog(kind, database) {
    userDialog = { kind, database };
    userName = "";
    userPass = "";
    showPass = false;
    userError = null;
    userSuccess = false;
  }

  function closeUserDialog() {
    userDialog = null;
  }

  function fillGeneratedPassword() {
    userPass = generatePassword();
    showPass = true;
  }

  async function handleCreateUser() {
    userError = null;
    if (!userName.trim() || !userPass) {
      userError = "Benutzername und Passwort erforderlich.";
      return;
    }
    creatingUser = true;
    // Dialog ist offen, solange dieser Handler erreichbar ist.
    const dialog = /** @type {{ kind: DbKind; database: string }} */ (
      userDialog
    );
    try {
      await createDbUser(
        dialog.kind,
        dialog.database,
        userName.trim(),
        userPass,
      );
      userSuccess = true;
    } catch (e) {
      userError = String(e);
    } finally {
      creatingUser = false;
    }
  }

  /** @param {KeyboardEvent} e */
  function onWindowKeydown(e) {
    if (e.key === "Escape" && userDialog) closeUserDialog();
  }

  $: anyLoading = DB_KINDS.some((k) => $dbLoadingKind[k]);

  onMount(() => {
    ensureServices();
    ensureDatabases();
  });
</script>

<svelte:window on:keydown={onWindowKeydown} />

<main class="mx-auto max-w-4xl px-8 py-8">
  <header class="mb-6 flex items-center justify-between">
    <div>
      <h1 class="text-2xl font-bold tracking-tight">Datenbanken</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Datenbanken und Benutzer verwalten
      </p>
    </div>
    <button
      class="flex items-center gap-2 rounded-lg bg-gray-200 px-3 py-1.5
             text-xs font-medium transition hover:bg-gray-300
             disabled:opacity-50 dark:bg-gray-800 dark:hover:bg-gray-700"
      on:click={loadDatabases}
      disabled={anyLoading}
    >
      <RotateCw size={14} class={anyLoading ? "animate-spin" : ""} />
      Aktualisieren
    </button>
  </header>

  <!-- Datenbank-Listen je Engine -->
  {#each DB_KINDS as kind (kind)}
    {@const available = $dbAvailable[kind]}
    {@const loaded = $dbLoaded[kind]}
    {@const port = portOf($services, kind)}
    {@const starting = $serviceBusy[kind] ?? false}
    <section class="mb-8" aria-labelledby="engine-{kind}">
      <div class="mb-3 flex items-center justify-between gap-3">
        <div class="flex items-center gap-3">
          <Database size={18} class="text-gray-500" />
          <h2 id="engine-{kind}" class="font-semibold">{ENGINE_NAMES[kind]}</h2>
          {#if loaded}
            <StatusBadge
              state={available ? "running" : "stopped"}
              labels={{ running: "Läuft", stopped: "Dienst nicht gestartet" }}
            />
          {/if}
          {#if port}
            <span class="text-xs text-gray-500">Port {port}</span>
          {/if}
        </div>

        {#if available && !formOpen[kind]}
          <button
            class="flex items-center gap-1.5 rounded-lg bg-accent-600 px-3
                   py-1.5 text-sm font-medium text-white transition
                   hover:bg-accent-500"
            on:click={() => openForm(kind)}
          >
            <Plus size={15} /> Neue Datenbank
          </button>
        {/if}
      </div>

      <!-- Inline-Formular -->
      {#if available && formOpen[kind]}
        <form
          class="mb-3 rounded-xl border border-gray-200 bg-white p-4
                 dark:border-gray-800 dark:bg-gray-900"
          on:submit|preventDefault={() => handleCreate(kind)}
        >
          <label
            for="db-name-{kind}"
            class="mb-1 block text-xs font-medium text-gray-500"
          >
            Name der neuen {ENGINE_NAMES[kind]}-Datenbank
          </label>
          <div class="flex gap-2">
            <input
              id="db-name-{kind}"
              type="text"
              bind:value={newName[kind]}
              placeholder="meine_app"
              autocomplete="off"
              spellcheck="false"
              use:focusOnMount
              on:keydown={(e) => e.key === "Escape" && closeForm(kind)}
              class="h-10 min-w-0 flex-1 rounded-lg border border-gray-300
                     bg-white px-3 text-sm outline-hidden
                     focus:border-accent-500 dark:border-gray-700
                     dark:bg-gray-800 dark:text-gray-100"
            />
            <button
              type="submit"
              class="flex h-10 items-center gap-2 rounded-lg bg-accent-600 px-4
                     text-sm font-medium text-white transition
                     hover:bg-accent-500 disabled:opacity-50"
              disabled={creating[kind]}
            >
              <Plus size={16} />
              {creating[kind] ? "Erstelle …" : "Anlegen"}
            </button>
            <button
              type="button"
              class="h-10 rounded-lg bg-gray-200 px-3 text-sm transition
                     hover:bg-gray-300 dark:bg-gray-800 dark:hover:bg-gray-700"
              on:click={() => closeForm(kind)}
            >
              Abbrechen
            </button>
          </div>
          {#if createError[kind]}
            <p class="mt-2 text-xs text-status-stopped">{createError[kind]}</p>
          {/if}
        </form>
      {/if}

      {#if !loaded}
        <div class="flex items-center gap-2 text-sm text-gray-500">
          <RotateCw size={16} class="animate-spin" /> Wird geladen …
        </div>
      {:else if !available}
        <EmptyState
          compact
          title="{ENGINE_NAMES[kind]}-Dienst ist nicht gestartet"
          text="Starte den Dienst, um Datenbanken anzulegen und zu verwalten."
        >
          <button
            class="flex items-center gap-2 rounded-lg bg-status-running/10 px-4
                   py-2 text-sm font-medium text-status-running transition
                   hover:bg-status-running/20 disabled:opacity-50"
            on:click={() => startEngine(kind)}
            disabled={starting}
          >
            {#if starting}
              <RotateCw size={15} class="animate-spin" /> Startet …
            {:else}
              <Play size={15} /> Dienst starten
            {/if}
          </button>
        </EmptyState>
      {:else if $dbLoadError[kind]}
        <EmptyState
          compact
          title="Datenbanken konnten nicht gelesen werden"
          text="Der Dienst läuft, antwortet aber noch nicht. Direkt nach dem Start kann das einige Sekunden dauern."
        >
          <button
            class="flex items-center gap-2 rounded-lg bg-gray-200 px-4 py-2
                   text-sm font-medium transition hover:bg-gray-300
                   dark:bg-gray-800 dark:hover:bg-gray-700"
            on:click={() => loadEngine(kind)}
            disabled={$dbLoadingKind[kind]}
          >
            <RotateCw
              size={15}
              class={$dbLoadingKind[kind] ? "animate-spin" : ""}
            />
            Erneut versuchen
          </button>
        </EmptyState>
      {:else if $databases[kind].length === 0}
        <EmptyState
          compact
          title="Noch keine Datenbanken"
          text="Lege die erste Datenbank für {ENGINE_NAMES[kind]} an."
        >
          {#if !formOpen[kind]}
            <button
              class="flex items-center gap-1.5 rounded-lg bg-accent-600 px-3
                     py-1.5 text-sm font-medium text-white transition
                     hover:bg-accent-500"
              on:click={() => openForm(kind)}
            >
              <Plus size={15} /> Neue Datenbank
            </button>
          {/if}
        </EmptyState>
      {:else}
        <div class="space-y-2">
          {#each $databases[kind] as db (db.name)}
            <div
              class="flex items-center justify-between rounded-xl border
                     border-gray-200 bg-white p-3
                     dark:border-gray-800 dark:bg-gray-900"
            >
              <div class="flex min-w-0 items-center gap-2">
                <Database size={16} class="shrink-0 text-accent-600" />
                <span class="truncate font-medium">{db.name}</span>
              </div>
              <div class="flex items-center gap-2">
                {#if port}
                  <span
                    class="flex items-center gap-0.5 text-xs text-gray-500"
                    title="Verbindungs-URL (Admin-Zugang, lokal)"
                  >
                    <Link size={13} /> URL
                    <CopyButton
                      value={connectionUrl(kind, db.name, port)}
                      label="Verbindungs-URL"
                    />
                  </span>
                {/if}
                <button
                  class="flex items-center gap-1.5 rounded-lg bg-gray-200 px-3
                         py-1.5 text-sm transition hover:bg-gray-300
                         dark:bg-gray-800 dark:hover:bg-gray-700"
                  on:click={() => openUserDialog(kind, db.name)}
                  title="Benutzer anlegen"
                >
                  <UserPlus size={14} /> Benutzer
                </button>
                <button
                  class="flex items-center justify-center rounded-lg
                         bg-status-stopped/10 px-3 py-1.5 text-status-stopped
                         transition hover:bg-status-stopped/20"
                  on:click={() => dropDatabase(kind, db.name)}
                  title="Datenbank löschen"
                  aria-label="Datenbank {db.name} löschen"
                >
                  <Trash2 size={14} />
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/each}
</main>

<!-- Benutzer-Dialog -->
{#if userDialog}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
    on:click={closeUserDialog}
  >
    <div
      class="w-full max-w-md rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
      role="dialog"
      aria-modal="true"
      aria-labelledby="user-dialog-title"
      tabindex="-1"
      on:click|stopPropagation
      on:keydown|stopPropagation={(e) => e.key === "Escape" && closeUserDialog()}
    >
      <div class="mb-4 flex items-center justify-between">
        <h3 id="user-dialog-title" class="font-semibold">
          Benutzer für „{userDialog.database}"
        </h3>
        <button
          class="rounded-sm p-1 text-gray-400 hover:bg-gray-100
                 dark:hover:bg-gray-800"
          on:click={closeUserDialog}
          aria-label="Schließen"
        >
          <X size={18} />
        </button>
      </div>

      {#if userSuccess}
        <div
          class="rounded-lg bg-status-running/10 p-4 text-sm text-status-running"
        >
          Benutzer „{userName}" wurde angelegt und hat alle Rechte auf
          „{userDialog.database}".
        </div>
        <div
          class="mt-3 flex items-center justify-between rounded-lg border
                 border-gray-200 px-3 py-2 text-sm dark:border-gray-800"
        >
          <span class="text-gray-500">Passwort</span>
          <span class="flex items-center gap-1 font-mono">
            {userPass}
            <CopyButton value={userPass} label="Passwort" />
          </span>
        </div>
        <button
          class="mt-4 w-full rounded-lg bg-accent-600 px-4 py-2 text-sm
                 font-medium text-white transition hover:bg-accent-500"
          on:click={closeUserDialog}
        >
          Schließen
        </button>
      {:else}
        <form on:submit|preventDefault={handleCreateUser}>
          <div class="space-y-3">
            <div>
              <label
                for="user-name"
                class="mb-1 block text-xs font-medium text-gray-500"
              >
                Benutzername
              </label>
              <input
                id="user-name"
                type="text"
                bind:value={userName}
                placeholder="app_user"
                autocomplete="off"
                spellcheck="false"
                use:focusOnMount
                class="h-10 w-full rounded-lg border border-gray-300 bg-white
                       px-3 text-sm outline-hidden focus:border-accent-500
                       dark:border-gray-700 dark:bg-gray-800 dark:text-gray-100"
              />
            </div>
            <div>
              <label
                for="user-pass"
                class="mb-1 block text-xs font-medium text-gray-500"
              >
                Passwort
              </label>
              <div class="flex gap-2">
                <div class="relative min-w-0 flex-1">
                  <input
                    id="user-pass"
                    type={showPass ? "text" : "password"}
                    bind:value={userPass}
                    autocomplete="new-password"
                    class="h-10 w-full rounded-lg border border-gray-300
                           bg-white pr-10 pl-3 text-sm outline-hidden
                           focus:border-accent-500 dark:border-gray-700
                           dark:bg-gray-800 dark:text-gray-100"
                  />
                  <button
                    type="button"
                    class="absolute top-1/2 right-2 -translate-y-1/2 rounded-sm
                           p-1 text-gray-500 hover:text-gray-800
                           dark:hover:text-gray-200"
                    on:click={() => (showPass = !showPass)}
                    aria-label={showPass
                      ? "Passwort verbergen"
                      : "Passwort anzeigen"}
                  >
                    {#if showPass}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
                  </button>
                </div>
                <button
                  type="button"
                  class="flex h-10 items-center gap-1.5 rounded-lg bg-gray-200
                         px-3 text-sm transition hover:bg-gray-300
                         dark:bg-gray-800 dark:hover:bg-gray-700"
                  on:click={fillGeneratedPassword}
                  title="Sicheres Passwort erzeugen"
                >
                  <Dices size={15} /> Erzeugen
                </button>
              </div>
            </div>
          </div>

          {#if userError}
            <p class="mt-2 text-sm text-status-stopped">{userError}</p>
          {/if}

          <button
            type="submit"
            class="mt-4 flex w-full items-center justify-center gap-2
                   rounded-lg bg-accent-600 px-4 py-2 text-sm font-medium
                   text-white transition hover:bg-accent-500
                   disabled:opacity-50"
            disabled={creatingUser}
          >
            <UserPlus size={16} />
            {creatingUser ? "Erstelle …" : "Benutzer anlegen"}
          </button>
        </form>
      {/if}
    </div>
  </div>
{/if}
