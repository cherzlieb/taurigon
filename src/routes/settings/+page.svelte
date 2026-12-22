<script>
  import { getVersion } from "@tauri-apps/api/app";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, tick } from "svelte";
  import {
    Check,
    Sun,
    Moon,
    CodeXml,
    RotateCcw,
    RotateCw,
    TriangleAlert,
    ShieldCheck,
    SquareTerminal,
    ExternalLink,
  } from "@lucide/svelte";
  import { theme } from "#lib/stores/theme";
  import { accent, ACCENT_COLORS } from "#lib/stores/accent";
  import {
    editorCommand,
    defaultProjectType,
    defaultPhpVersion,
    windowMode,
    windowSizePreset,
    uiScale,
    windowWidth,
    windowHeight,
    titlebar,
    terminalShell,
    terminalFontSize,
    terminalTheme,
    autostartServices,
    autostartWeb,
    refreshInterval,
    resetPreferences,
  } from "#lib/stores/settings";
  import {
    TERMINAL_FONT,
    REFRESH_INTERVALS,
    parseFontSize,
    parseRefreshInterval,
    WINDOW_SIZE,
    WINDOW_PRESETS,
    CUSTOM_SIZE,
    UI_SCALE,
    UI_SCALE_PRESETS,
    CUSTOM_SCALE,
    parseUiScale,
    parseUiScaleInput,
    uiScalePreset,
    parseWindowWidth,
    parseWindowHeight,
  } from "#lib/stores/preferences";
  import { currentWindowSize } from "#lib/stores/window";
  import { phpVersions, loadPhpVersions } from "#lib/stores/projects";
  import { phpVersionOptions } from "#lib/stores/php";
  import {
    systemInfo,
    ensureSystemInfo,
    fetchAppPaths,
    fetchShells,
    fetchEnginePreference,
    setEnginePreference,
  } from "#lib/stores/system";
  import { refreshAll } from "#lib/stores/services";
  import {
    sslStatus,
    sslLoading,
    sslError,
    loadSslStatus,
    ensureSslStatus,
    sslState,
    SSL_STATE_LABELS,
    NSS_TOOL_COMMANDS,
    nssCaBusy,
    installNssCa,
    windowsCaView,
    WINDOWS_CA_LABELS,
    windowsCaBusy,
    installWindowsCa,
  } from "#lib/stores/ssl";
  import { openTerminal } from "#lib/stores/terminals";
  import { toast, errorText } from "#lib/stores/toast";
  import Select from "#lib/components/Select.svelte";
  import CopyField from "#lib/components/CopyField.svelte";
  import StatusBadge from "#lib/components/StatusBadge.svelte";

  const projectTypeOptions = [
    { value: "php", label: "PHP" },
    { value: "static", label: "Statisch (HTML)" },
  ];
  const windowModeOptions = [
    { value: "windowed", label: "Fenster" },
    { value: "maximized", label: "Maximiert (mit Rahmen)" },
    { value: "fullscreen", label: "Vollbild" },
  ];
  const sizeOptions = [
    ...WINDOW_PRESETS.map((p) => ({ value: p.id, label: p.label })),
    { value: CUSTOM_SIZE, label: "Benutzerdefiniert …" },
  ];
  const titlebarOptions = [
    { value: "system", label: "System-Titelleiste" },
    { value: "custom", label: "Eigene (Minimieren, Maximieren, Schließen)" },
  ];
  const terminalThemeOptions = [
    { value: "auto", label: "Wie die App" },
    { value: "dark", label: "Dunkel" },
    { value: "light", label: "Hell" },
  ];
  const refreshOptions = REFRESH_INTERVALS.map((s) => ({
    value: String(s),
    label: s === 0 ? "Aus" : `Alle ${s} Sekunden`,
  }));

  $: phpOptions = [
    { value: "", label: "Standard (empfohlen)" },
    ...phpVersionOptions($phpVersions),
  ];

  // ---- HTTPS / SSL ----------------------------------------------------------

  $: ssl = sslState($sslStatus);

  /** Öffnet ein Terminal und trägt die CA dort in den Systemspeicher ein. */
  function installSystemCa() {
    const command = $sslStatus?.trust_command;
    if (!command) return;
    openTerminal("CA", "", { command });
    toast.info(
      "Die CA wird im Terminal eingetragen. Danach „Status erneut prüfen“ klicken.",
    );
  }

  /** @param {boolean | null | undefined} trusted */
  const trustText = (trusted) =>
    trusted === true ? "Eingetragen" : trusted === false ? "Nicht eingetragen" : "Nicht prüfbar";

  $: winCa = windowsCaView($sslStatus);

  /** WindowsCaState → Zustand der StatusBadge (Farbe). */
  const WIN_CA_BADGE = /** @type {const} */ ({
    installed: "running",
    missing: "stopped",
    unknown: "not_found",
  });
  const WIN_CA_BADGE_LABELS = {
    running: WINDOWS_CA_LABELS.installed,
    stopped: WINDOWS_CA_LABELS.missing,
    not_found: WINDOWS_CA_LABELS.unknown,
  };

  async function recheckSsl() {
    await loadSslStatus({ refresh: true });
    if ($sslError) return;
    const state = sslState($sslStatus);
    const win = windowsCaView($sslStatus);
    if (state === "untrusted" && win.show) {
      toast.info("Die CA ist noch nicht in Windows eingetragen.");
    } else if (state === "ready") {
      toast.success("HTTPS ist bereit.");
    } else {
      toast.info(`SSL-Status: ${SSL_STATE_LABELS[state]}`);
    }
  }

  // ---- Shells / Pfade / Engine -------------------------------------------

  /** @type {string[]} */
  let shells = [];
  $: shellOptions = [
    { value: "", label: "Standard des Systems" },
    ...shells.map((s) => ({ value: s, label: s })),
  ];

  /** @type {import("#lib/stores/system").AppPaths | null} */
  let paths = null;
  /** @type {"auto" | "podman" | "docker"} */
  let enginePref = "auto";
  let engineSaving = false;

  $: engineOptions = [
    { value: "auto", label: "Automatisch (Podman bevorzugt)" },
    ...(($systemInfo?.available_engines ?? []).map((e) => ({
      value: e,
      label: e === "podman" ? "Podman" : "Docker",
    }))),
  ];

  /** @param {string} value */
  async function changeEngine(value) {
    const next = /** @type {"auto" | "podman" | "docker"} */ (value);
    engineSaving = true;
    try {
      await setEnginePreference(next);
      enginePref = next;
      await refreshAll();
      toast.success("Engine gewechselt");
    } catch (e) {
      toast.error(`Engine konnte nicht gewechselt werden: ${e}`);
      enginePref = await fetchEnginePreference().catch(() => "auto");
    } finally {
      engineSaving = false;
    }
  }

  /** @param {Event} e */
  function onWidth(e) {
    windowWidth.set(
      parseWindowWidth(/** @type {HTMLInputElement} */ (e.currentTarget).value),
    );
  }

  /** @param {Event} e */
  function onHeight(e) {
    windowHeight.set(
      parseWindowHeight(/** @type {HTMLInputElement} */ (e.currentTarget).value),
    );
  }

  /** Übernimmt die aktuelle Fenstergröße als Standardgröße. */
  async function takeCurrentSize() {
    const size = await currentWindowSize();
    if (!size) return;
    windowWidth.set(parseWindowWidth(size.width));
    windowHeight.set(parseWindowHeight(size.height));
    windowSizePreset.set(CUSTOM_SIZE);
    toast.success(`Standardgröße: ${size.width} × ${size.height}`);
  }

  // Skalierung: Schnellwahl oder freie Eingabe unter „Eigene“. Die Eingabe
  // wird erst bei Enter/Verlassen des Felds übernommen (sonst würde bei jedem
  // Tastendruck gezoomt). Ungültiges wird am Feld gemeldet, nicht geklemmt –
  // wie beim Port-Editor sieht man so, warum sich nichts ändert.
  /** @type {string | number | null} */
  let scaleDraft = $uiScale;
  /** @type {string | null} */
  let scaleError = null;
  $: scaleDraft = $uiScale;

  // Schnellwahl: aktiv ist die Vorgabe mit genau diesem Wert, sonst „Eigene“.
  // „Eigene“ lässt sich auch bei einem Vorgabewert öffnen, um das Feld zu zeigen.
  let customScaleOpen = false;
  $: scaleChoice = customScaleOpen ? CUSTOM_SCALE : uiScalePreset($uiScale);
  $: customActive = scaleChoice === CUSTOM_SCALE;

  /** @param {number} value */
  function selectScalePreset(value) {
    customScaleOpen = false;
    scaleError = null;
    uiScale.set(parseUiScale(value));
  }

  async function openCustomScale() {
    customScaleOpen = true;
    await tick();
    const field = /** @type {HTMLInputElement | null} */ (
      document.getElementById("ui-scale")
    );
    field?.focus();
    field?.select();
  }

  function commitScale() {
    const result = parseUiScaleInput(scaleDraft);
    if (!result.ok) {
      scaleError = result.error;
      return;
    }
    scaleError = null;
    if (result.value !== $uiScale) uiScale.set(result.value);
    scaleDraft = result.value;
  }

  /** @param {KeyboardEvent} e */
  function onScaleKeydown(e) {
    if (e.key === "Enter") {
      e.preventDefault();
      commitScale();
    } else if (e.key === "Escape") {
      e.preventDefault();
      scaleDraft = $uiScale;
      scaleError = null;
    }
  }

  /** @param {Event} e */
  function onFontSize(e) {
    terminalFontSize.set(
      parseFontSize(/** @type {HTMLInputElement} */ (e.currentTarget).value),
    );
  }

  let appVersion = "";

  async function openRepository() {
    try {
      await invoke("cmd_open_repository");
    } catch (e) {
      toast.error(errorText("Repository konnte nicht geöffnet werden", e));
    }
  }

  onMount(async () => {
    getVersion()
      .then((v) => (appVersion = v))
      .catch(() => {});
    ensureSystemInfo();
    ensureSslStatus();
    loadPhpVersions();
    [shells, paths, enginePref] = await Promise.all([
      fetchShells().catch(() => []),
      fetchAppPaths().catch(() => null),
      fetchEnginePreference().catch(() => /** @type {"auto"} */ ("auto")),
    ]);
  });
</script>

<main class="mx-auto max-w-4xl px-8 py-8">
  <header class="mb-8 flex items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold tracking-tight">Einstellungen</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Erscheinungsbild, Standards, Terminal und Verhalten von Taurigon
      </p>
    </div>
    <button
      class="flex shrink-0 items-center gap-2 rounded-lg bg-gray-200 px-3 py-2
             text-sm font-medium transition hover:bg-gray-300
             dark:bg-gray-800 dark:hover:bg-gray-700"
      on:click={() => {
        resetPreferences();
        toast.success("Einstellungen zurückgesetzt");
      }}
      title="Editor, Standards, Terminal und Verhalten zurücksetzen (nicht das Erscheinungsbild)"
    >
      <RotateCcw size={15} /> Auf Standard zurücksetzen
    </button>
  </header>
  <!-- Erscheinungsbild (Theme) -->
  <section class="mb-8">
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      Erscheinungsbild
    </h2>
    <div
      class="rounded-xl border border-gray-200 bg-white p-4
             dark:border-gray-800 dark:bg-gray-900"
    >
      <div class="flex gap-3">
        <!-- Light -->
        <button
          class="flex flex-1 items-center justify-center gap-2 rounded-lg
                 border px-4 py-3 text-sm font-medium transition"
          class:border-accent-600={$theme === "light"}
          class:bg-accent-600={$theme === "light"}
          class:text-white={$theme === "light"}
          class:border-gray-200={$theme !== "light"}
          class:dark:border-gray-700={$theme !== "light"}
          class:hover:bg-gray-100={$theme !== "light"}
          class:dark:hover:bg-gray-800={$theme !== "light"}
          on:click={() => theme.set("light")}
        >
          <Sun size={18} /> Hell
        </button>

        <!-- Dark -->
        <button
          class="flex flex-1 items-center justify-center gap-2 rounded-lg
                 border px-4 py-3 text-sm font-medium transition"
          class:border-accent-600={$theme === "dark"}
          class:bg-accent-600={$theme === "dark"}
          class:text-white={$theme === "dark"}
          class:border-gray-200={$theme !== "dark"}
          class:dark:border-gray-700={$theme !== "dark"}
          class:hover:bg-gray-100={$theme !== "dark"}
          class:dark:hover:bg-gray-800={$theme !== "dark"}
          on:click={() => theme.set("dark")}
        >
          <Moon size={18} /> Dunkel
        </button>
      </div>
    </div>
  </section>

  <!-- Akzentfarbe -->
  <section>
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      Akzentfarbe
    </h2>
    <div
      class="rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
    >
      <div class="grid grid-cols-5 gap-4 sm:grid-cols-10">
        {#each ACCENT_COLORS as color (color.id)}
          {@const selected = $accent.id === color.id}
          <button
            class="group relative flex aspect-square items-center justify-center
                   rounded-full transition hover:scale-110"
            style="background-color: {color.preview}"
            on:click={() => accent.select(color.id)}
            title={color.name}
            aria-label={color.name}
          >
            {#if selected}
              <Check size={18} class="text-white" strokeWidth={3} />
            {/if}
          </button>
        {/each}
      </div>

      <p class="mt-4 text-sm text-gray-500">
        Ausgewählt: <span class="font-medium">{$accent.name}</span>
      </p>
    </div>
  </section>
  <!-- Editor -->
  <section class="mt-8">
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      Editor
    </h2>
    <div
      class="rounded-xl border border-gray-200 bg-white p-5
            dark:border-gray-800 dark:bg-gray-900"
    >
      <label class="mb-2 flex items-center gap-2 text-sm font-medium">
        <CodeXml size={16} /> Editor-Befehl
      </label>
      <input
        type="text"
        bind:value={$editorCommand}
        placeholder="code {'{path}'}"
        class="w-full rounded-lg border border-gray-300 bg-white px-3 py-2
              text-sm outline-hidden focus:border-accent-500
              dark:border-gray-700 dark:bg-gray-800"
      />
      <p class="mt-2 text-xs text-gray-500">
        Befehl zum Öffnen eines Projekts. <code>{"{path}"}</code> wird durch den
        Projektpfad ersetzt (sonst angehängt).
        Beispiele: <code>code {"{path}"}</code>, <code>subl {"{path}"}</code>,
        <code>zed {"{path}"}</code>. Terminal-Editoren brauchen einen Wrapper,
        z. B. <code>kitty nvim {"{path}"}</code>.
      </p>
    </div>
  </section>

  <!-- Projekte -->
  <section class="mt-8">
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      Projekte
    </h2>
    <div
      class="space-y-4 rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
    >
      <div class="flex flex-wrap gap-4">
        <div>
          <p class="mb-1 text-xs font-medium text-gray-500">Standard-Typ</p>
          <div class="w-48">
            <Select options={projectTypeOptions} bind:value={$defaultProjectType} />
          </div>
        </div>
        {#if $defaultProjectType === "php"}
          <div>
            <p class="mb-1 text-xs font-medium text-gray-500">Standard-PHP-Version</p>
            <div class="w-56">
              <Select options={phpOptions} bind:value={$defaultPhpVersion} />
            </div>
          </div>
        {/if}
      </div>
      <p class="text-xs text-gray-500">
        Vorauswahl im Formular „Neues Projekt“.
      </p>
    </div>
  </section>

  <!-- HTTPS / SSL -->
  <section class="mt-8" id="https" aria-labelledby="https-heading">
    <h2
      id="https-heading"
      class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500"
    >
      HTTPS / SSL
    </h2>
    <div
      class="space-y-4 rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
    >
      <div class="flex flex-wrap items-center justify-between gap-3">
        <p class="flex items-center gap-2 text-sm" role="status">
          <span
            class="h-2.5 w-2.5 shrink-0 rounded-full"
            class:bg-status-running={ssl === "ready"}
            class:bg-amber-500={ssl === "untrusted"}
            class:bg-status-unknown={ssl === "unknown"}
            aria-hidden="true"
          ></span>
          <span class="font-medium">
            {$sslLoading && !$sslStatus ? "Wird geprüft …" : SSL_STATE_LABELS[ssl]}
          </span>
        </p>
        <button
          class="flex items-center gap-1.5 rounded-lg bg-gray-200 px-3 py-2
                 text-sm font-medium transition hover:bg-gray-300
                 disabled:opacity-50 dark:bg-gray-800 dark:hover:bg-gray-700"
          on:click={recheckSsl}
          disabled={$sslLoading}
        >
          <RotateCw size={15} class={$sslLoading ? "animate-spin" : ""} />
          Status erneut prüfen
        </button>
      </div>

      {#if $sslError}
        <p class="text-xs text-red-600 dark:text-red-400" role="alert">
          Status konnte nicht geprüft werden: {$sslError}
        </p>
      {/if}

      {#if $sslStatus?.ca_error}
        <p class="text-xs text-red-600 dark:text-red-400" role="alert">
          {$sslStatus.ca_error}
        </p>
      {/if}

      {#if ssl === "ready"}
        <p class="flex items-start gap-1.5 text-sm">
          <ShieldCheck size={16} class="mt-0.5 shrink-0 text-status-running" aria-hidden="true" />
          <span>
            HTTPS kann pro Projekt auf der Seite
            <a href="/projects" class="text-accent-600 underline hover:text-accent-500">Projekte</a>
            aktiviert werden.
          </span>
        </p>
      {:else if ssl === "untrusted"}
        <p class="text-sm">
          Die lokale Zertifizierungsstelle (CA) von Taurigon ist angelegt. Damit
          der Browser keine Warnung zeigt, muss sie einmalig eingetragen werden.
        </p>
      {/if}

      {#if $sslStatus?.ca_root}
        <div
          class="space-y-3 border-t border-gray-200 pt-4 dark:border-gray-800"
          aria-labelledby="linux-ca-heading"
          role="group"
        >
          <h3 id="linux-ca-heading" class="text-sm font-medium">Linux</h3>
          <dl class="grid grid-cols-[14rem_1fr] gap-x-4 gap-y-1 text-sm">
            <dt class="text-gray-500">Systemspeicher</dt>
            <dd>{trustText($sslStatus.system_trusted)}</dd>
            <dt class="text-gray-500">Chrome/Firefox (NSS)</dt>
            <dd>{trustText($sslStatus.nss_trusted)}</dd>
          </dl>
          <div class="flex flex-wrap gap-2">
            {#if $sslStatus.trust_command && $sslStatus.system_trusted !== true}
              <button
                class="flex items-center gap-1.5 rounded-lg bg-accent-600 px-3 py-2
                       text-sm font-medium text-white transition hover:bg-accent-500"
                on:click={installSystemCa}
              >
                <SquareTerminal size={15} /> In Systemspeicher eintragen
              </button>
            {/if}
            {#if $sslStatus.nss_tool_available && $sslStatus.nss_trusted !== true}
              <button
                class="flex items-center gap-1.5 rounded-lg bg-accent-600 px-3 py-2
                       text-sm font-medium text-white transition hover:bg-accent-500
                       disabled:cursor-wait disabled:opacity-60"
                on:click={installNssCa}
                disabled={$nssCaBusy}
                aria-busy={$nssCaBusy}
              >
                <ShieldCheck size={15} aria-hidden="true" /> Für Chrome/Firefox eintragen
              </button>
            {/if}
          </div>
          {#if $sslStatus.trust_command && $sslStatus.system_trusted !== true}
            <div class="space-y-1.5 text-xs text-gray-500">
              <p>Führt aus (fragt nach dem sudo-Passwort):</p>
              <CopyField value={$sslStatus.trust_command} label="Trust-Befehl" />
            </div>
          {/if}
          {#if !$sslStatus.nss_tool_available}
            <p class="text-xs text-gray-500">
              Für Chrome/Firefox unter Linux wird <code>certutil</code> benötigt:
            </p>
            <dl class="grid grid-cols-[9rem_1fr] items-start gap-x-4 gap-y-1.5 text-xs">
              {#each NSS_TOOL_COMMANDS as item (item.distro)}
                <dt class="text-gray-500">{item.distro}</dt>
                <dd class="min-w-0">
                  <CopyField value={item.command} label="Befehl für {item.distro}" />
                </dd>
              {/each}
            </dl>
          {/if}
        </div>
      {/if}

      {#if winCa.show}
        <div
          class="space-y-2 border-t border-gray-200 pt-4 dark:border-gray-800"
          aria-labelledby="windows-ca-heading"
          role="group"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 id="windows-ca-heading" class="text-sm font-medium">
              Windows-Zertifikatsspeicher
            </h3>
            <StatusBadge state={WIN_CA_BADGE[winCa.state]} labels={WIN_CA_BADGE_LABELS} />
          </div>
          <p class="text-sm">
            Taurigon läuft unter WSL, der Browser aber unter Windows. Damit er
            den Zertifikaten vertraut, muss die CA im
            Windows-Zertifikatsspeicher eingetragen sein.
          </p>
          {#if winCa.blockedReason}
            <p
              class="flex items-start gap-1.5 text-xs text-amber-700 dark:text-amber-400"
              role="note"
            >
              <TriangleAlert size={13} class="mt-0.5 shrink-0" aria-hidden="true" />
              <span>{winCa.blockedReason}</span>
            </p>
          {:else if winCa.canInstall}
            <button
              class="flex items-center gap-1.5 rounded-lg bg-accent-600 px-3 py-2
                     text-sm font-medium text-white transition hover:bg-accent-500
                     disabled:cursor-wait disabled:opacity-60"
              on:click={installWindowsCa}
              disabled={$windowsCaBusy}
              aria-busy={$windowsCaBusy}
            >
              {#if $windowsCaBusy}
                <RotateCw size={15} class="animate-spin" aria-hidden="true" />
                Warte auf Windows-Bestätigung …
              {:else}
                <ShieldCheck size={15} aria-hidden="true" /> CA in Windows eintragen
              {/if}
            </button>
            <p class="text-xs text-gray-500" aria-live="polite">
              Windows zeigt eine Sicherheitswarnung – mit „Ja“ bestätigen.
              Danach den Browser komplett neu starten (alle Fenster schließen).
            </p>
          {/if}
          {#if winCa.thumbprint}
            <div class="space-y-1.5 text-xs text-gray-500">
              <p>Fingerabdruck der CA (mit dem Windows-Dialog vergleichen):</p>
              <CopyField value={winCa.thumbprint} label="Fingerabdruck" />
            </div>
          {/if}
          {#if winCa.command && winCa.state !== "installed"}
            <div class="space-y-1.5 text-xs text-gray-500">
              <p>Manuell ausführen:</p>
              <CopyField value={winCa.command} label="Windows-CA-Befehl" />
            </div>
          {/if}
        </div>
      {/if}

      {#if $sslStatus?.ca_root}
        <dl class="grid grid-cols-[9rem_1fr] gap-x-4 text-sm">
          <dt class="text-gray-500">CA-Ordner</dt>
          <dd class="min-w-0">
            <CopyField value={$sslStatus.ca_root} label="CA-Ordner" />
          </dd>
        </dl>
      {/if}

      <p class="text-xs text-gray-500">
        Taurigon erstellt die Zertifikate selbst; die CA gilt nur für <code>.localhost</code> und ihr privater Schlüssel verlässt deinen Rechner nicht. Den HTTPS-Port des Proxys (Standard
        8443) änderst du unter
        <a href="/services" class="text-accent-600 underline hover:text-accent-500">Dienste</a>
        → Nginx-Proxy.
      </p>
    </div>
  </section>

  <!-- Fenster -->
  <section class="mt-8">
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      Fenster
    </h2>
    <div
      class="space-y-4 rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
    >
      <div class="flex flex-wrap gap-4">
        <div>
          <p class="mb-1 text-xs font-medium text-gray-500">Fenstermodus</p>
          <div class="w-64">
            <Select options={windowModeOptions} bind:value={$windowMode} />
          </div>
        </div>
        <div>
          <p class="mb-1 text-xs font-medium text-gray-500">Titelleiste</p>
          <div class="w-80">
            <Select options={titlebarOptions} bind:value={$titlebar} />
          </div>
        </div>
      </div>

      <div class="flex flex-wrap items-end gap-3">
        <div>
          <p class="mb-1 text-xs font-medium text-gray-500">Fenstergröße</p>
          <div class="w-80">
            <Select options={sizeOptions} bind:value={$windowSizePreset} />
          </div>
        </div>
        {#if $windowSizePreset === CUSTOM_SIZE}
          <div>
            <label for="win-width" class="mb-1 block text-xs font-medium text-gray-500">
              Breite (px)
            </label>
            <input
              id="win-width"
              type="number"
              min={WINDOW_SIZE.minWidth}
              max={WINDOW_SIZE.maxWidth}
              value={$windowWidth}
              on:change={onWidth}
              class="h-10 w-28 rounded-lg border border-gray-300 bg-white px-3
                     text-sm outline-hidden focus:border-accent-500
                     dark:border-gray-700 dark:bg-gray-800"
            />
          </div>
          <div>
            <label for="win-height" class="mb-1 block text-xs font-medium text-gray-500">
              Höhe (px)
            </label>
            <input
              id="win-height"
              type="number"
              min={WINDOW_SIZE.minHeight}
              max={WINDOW_SIZE.maxHeight}
              value={$windowHeight}
              on:change={onHeight}
              class="h-10 w-28 rounded-lg border border-gray-300 bg-white px-3
                     text-sm outline-hidden focus:border-accent-500
                     dark:border-gray-700 dark:bg-gray-800"
            />
          </div>
        {/if}
        <button
          class="h-10 rounded-lg bg-gray-200 px-3 text-sm font-medium transition
                 hover:bg-gray-300 dark:bg-gray-800 dark:hover:bg-gray-700"
          on:click={takeCurrentSize}
        >
          Aktuelle Größe übernehmen
        </button>
      </div>

      <div>
        <div
          id="ui-scale-label"
          class="mb-1 flex items-center justify-between text-xs font-medium text-gray-500"
        >
          <span>Skalierung der Oberfläche</span>
          <span class="text-sm font-semibold text-gray-900 dark:text-gray-100">
            {$uiScale} %
          </span>
        </div>
        <div class="flex gap-2" role="group" aria-labelledby="ui-scale-label">
          {#each UI_SCALE_PRESETS as preset (preset.id)}
            {@const active = scaleChoice === preset.id}
            <button
              type="button"
              class="flex-1 rounded-lg border px-3 py-2 text-sm font-medium transition"
              class:border-accent-600={active}
              class:bg-accent-600={active}
              class:text-white={active}
              class:border-gray-200={!active}
              class:dark:border-gray-700={!active}
              class:hover:bg-gray-100={!active}
              class:dark:hover:bg-gray-800={!active}
              aria-pressed={active}
              on:click={() => selectScalePreset(preset.value)}
            >
              {preset.label} <span class="text-xs opacity-75">({preset.value} %)</span>
            </button>
          {/each}
          <button
            type="button"
            class="flex-1 rounded-lg border px-3 py-2 text-sm font-medium transition"
            class:border-accent-600={customActive}
            class:bg-accent-600={customActive}
            class:text-white={customActive}
            class:border-gray-200={!customActive}
            class:dark:border-gray-700={!customActive}
            class:hover:bg-gray-100={!customActive}
            class:dark:hover:bg-gray-800={!customActive}
            aria-pressed={customActive}
            on:click={openCustomScale}
          >
            Eigene
          </button>
        </div>

        {#if customActive}
          <div class="mt-3">
            <label for="ui-scale" class="mb-1 block text-xs font-medium text-gray-500">
              Eigene Skalierung<span class="sr-only"> in Prozent</span>
            </label>
            <div class="flex items-center gap-2">
              <input
                id="ui-scale"
                type="number"
                inputmode="numeric"
                min={UI_SCALE.min}
                max={UI_SCALE.max}
                step="1"
                bind:value={scaleDraft}
                aria-invalid={scaleError ? "true" : undefined}
                aria-describedby={scaleError ? "ui-scale-error" : "ui-scale-hint"}
                on:input={() => (scaleError = null)}
                on:keydown={onScaleKeydown}
                on:blur={commitScale}
                class="h-10 w-28 rounded-lg border bg-white px-3 text-sm
                       outline-hidden focus:border-accent-500 dark:bg-gray-800
                       {scaleError
                  ? 'border-status-stopped'
                  : 'border-gray-300 dark:border-gray-700'}"
              />
              <span class="text-sm text-gray-500" aria-hidden="true">%</span>
            </div>
            {#if scaleError}
              <p
                id="ui-scale-error"
                class="mt-1 text-xs text-red-600 dark:text-red-400"
                role="alert"
              >{scaleError}</p>
            {:else}
              <p id="ui-scale-hint" class="mt-1 text-xs text-gray-500">
                Ganze Zahl von {UI_SCALE.min} bis {UI_SCALE.max} %. Enter
                übernimmt, Esc stellt den alten Wert wieder her.
              </p>
            {/if}
          </div>
        {/if}
      </div>

      <p class="text-xs text-gray-500">
        Die Fenstergröße gilt im Modus „Fenster“ (mindestens {WINDOW_SIZE.minWidth}
        × {WINDOW_SIZE.minHeight}); eigene Werte gibst du unter „Benutzerdefiniert“
        ein. Die Skalierung vergrößert oder verkleinert alle Elemente; unter
        „Eigene“ gibst du einen Wert von {UI_SCALE.min} bis {UI_SCALE.max} % ein. Mit der
        eigenen Titelleiste bleiben auch im
        Vollbild die Schaltflächen zum Minimieren, Maximieren und Schließen
        sichtbar („Vollbild mit Rahmen“); mit der System-Titelleiste blendet das
        System den Rahmen im Vollbild aus. <kbd>F11</kbd> schaltet Vollbild
        vorübergehend um.
      </p>
    </div>
  </section>

  <!-- Terminal -->
  <section class="mt-8">
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      Terminal
    </h2>
    <div
      class="space-y-4 rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
    >
      <div class="flex flex-wrap gap-4">
        <div>
          <p class="mb-1 text-xs font-medium text-gray-500">Shell</p>
          <div class="w-64">
            <Select options={shellOptions} bind:value={$terminalShell} />
          </div>
        </div>
        <div>
          <p class="mb-1 text-xs font-medium text-gray-500">Farbschema</p>
          <div class="w-48">
            <Select options={terminalThemeOptions} bind:value={$terminalTheme} />
          </div>
        </div>
        <div>
          <label for="terminal-font" class="mb-1 block text-xs font-medium text-gray-500">
            Schriftgröße (px)
          </label>
          <input
            id="terminal-font"
            type="number"
            min={TERMINAL_FONT.min}
            max={TERMINAL_FONT.max}
            value={$terminalFontSize}
            on:change={onFontSize}
            class="h-10 w-28 rounded-lg border border-gray-300 bg-white px-3
                   text-sm outline-hidden focus:border-accent-500
                   dark:border-gray-700 dark:bg-gray-800"
          />
        </div>
      </div>
      <div class="space-y-2 text-xs text-gray-500">
        <dl class="flex flex-wrap items-center gap-x-6 gap-y-1.5">
          {#each [["Kopieren", "C"], ["Einfügen", "V"]] as [action, key] (key)}
            <div class="flex items-center gap-2">
              <dt>{action}</dt>
              <dd class="flex items-center gap-1">
                <kbd>Strg</kbd>+<kbd>Umschalt</kbd>+<kbd>{key}</kbd>
              </dd>
            </div>
          {/each}
        </dl>
        <p>
          Gilt für neue und offene Terminals. Eine geänderte Shell wird erst in
          neuen Terminals verwendet.
        </p>
      </div>
    </div>
  </section>

  <!-- Verhalten -->
  <section class="mt-8">
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      Verhalten
    </h2>
    <div
      class="space-y-4 rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
    >
      <label class="flex cursor-pointer items-start gap-3">
        <input
          type="checkbox"
          class="mt-0.5 h-4 w-4 cursor-pointer accent-accent-600"
          bind:checked={$autostartServices}
        />
        <span>
          <span class="block text-sm font-medium">Dienste beim Start starten</span>
          <span class="block text-xs text-gray-500">
            Startet bereits angelegte, gestoppte Datendienste (MariaDB, Postgres …)
            beim Öffnen von Taurigon.
          </span>
        </span>
      </label>
      <label class="flex cursor-pointer items-start gap-3">
        <input
          type="checkbox"
          class="mt-0.5 h-4 w-4 cursor-pointer accent-accent-600"
          bind:checked={$autostartWeb}
        />
        <span>
          <span class="block text-sm font-medium">Webserver beim Start starten</span>
          <span class="block text-xs text-gray-500">
            Startet Nginx und die PHP-Container deiner Projekte.
          </span>
        </span>
      </label>
      <div>
        <p class="mb-1 text-xs font-medium text-gray-500">Status automatisch aktualisieren</p>
        <div class="w-56">
          <Select
            options={refreshOptions}
            value={String($refreshInterval)}
            onChange={(v) => refreshInterval.set(parseRefreshInterval(v))}
          />
        </div>
        <p class="mt-2 text-xs text-gray-500">
          Gleicht Dienst- und Webserver-Status im Hintergrund ab (z. B. wenn
          ein Container außerhalb von Taurigon gestoppt wurde). Pausiert, wenn
          das Fenster verborgen ist.
        </p>
      </div>
    </div>
  </section>

  <!-- System & Engine -->
  <section class="mt-8">
    <h2 class="mb-3 text-sm font-semibold uppercase tracking-wide text-gray-500">
      System &amp; Engine
    </h2>
    <div
      class="space-y-4 rounded-xl border border-gray-200 bg-white p-5
             dark:border-gray-800 dark:bg-gray-900"
    >
      <dl class="grid grid-cols-[10rem_1fr] gap-x-4 gap-y-2 text-sm">
        <dt class="text-gray-500">Engine</dt>
        <dd>
          {#if $systemInfo?.engine_kind}
            <span class="capitalize">{$systemInfo.engine_kind}</span>
            {$systemInfo.engine_version ?? ""}
          {:else}
            Keine Engine gefunden
          {/if}
        </dd>
        <dt class="text-gray-500">Modus</dt>
        <dd>{$systemInfo?.engine_mode ?? "–"}</dd>
        <dt class="text-gray-500">Distribution</dt>
        <dd class="capitalize">{$systemInfo?.distro ?? "–"}</dd>
        <dt class="text-gray-500">SELinux</dt>
        <dd>
          {$systemInfo
            ? $systemInfo.selinux_enforcing
              ? "Enforcing"
              : "Inaktiv / Permissive"
            : "–"}
        </dd>
        {#if paths}
          {#each [["Projekte", paths.projects], ["Nginx-Configs", paths.nginx_conf], ["Datenbank", paths.database]] as [label, value]}
            <dt class="text-gray-500">{label}</dt>
            <dd class="min-w-0">
              <CopyField {value} {label} />
            </dd>
          {/each}
        {/if}
      </dl>

      <div>
        <p class="mb-1 text-xs font-medium text-gray-500">Bevorzugte Container-Engine</p>
        <div class="w-72">
          <Select
            options={engineOptions}
            bind:value={enginePref}
            onChange={changeEngine}
          />
        </div>
        {#if engineSaving}
          <p class="mt-2 text-xs text-gray-500">Engine wird gewechselt …</p>
        {/if}
        <p class="mt-2 flex items-start gap-1.5 text-xs text-amber-700 dark:text-amber-400">
          <TriangleAlert size={13} class="mt-0.5 shrink-0" aria-hidden="true" />
          Container und Daten-Volumes der anderen Engine werden nicht
          übernommen – nach einem Wechsel erscheinen Dienste dort als
          „Nicht erstellt“.
        </p>
      </div>
    </div>
  </section>

  <footer class="mt-6 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-gray-500">
    <span>Taurigon {appVersion}</span>
    <button
      class="flex items-center gap-1 underline underline-offset-2
             hover:text-gray-700 dark:hover:text-gray-300"
      on:click={openRepository}
      title="https://github.com/cherzlieb/taurigon"
    >
      <ExternalLink size={12} aria-hidden="true" />
      Quellcode auf GitHub
    </button>
  </footer>
</main>
