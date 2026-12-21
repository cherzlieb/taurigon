<script>
  import { onMount } from "svelte";
  import { Check, Sun, Moon, CodeXml, RotateCcw, TriangleAlert } from "@lucide/svelte";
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
    parseUiScale,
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
  import { toast } from "#lib/stores/toast";
  import Select from "#lib/components/Select.svelte";
  import CopyButton from "#lib/components/CopyButton.svelte";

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

  // Skalierung: Anzeige folgt dem Schieberegler, gespeichert wird beim Loslassen
  // (sonst würde sich der Regler beim Ziehen unter dem Mauszeiger verschieben).
  let scaleDraft = $uiScale;
  $: scaleDraft = $uiScale;

  /** @param {Event} e */
  function commitScale(e) {
    uiScale.set(
      parseUiScale(/** @type {HTMLInputElement} */ (e.currentTarget).value),
    );
  }

  /** @param {Event} e */
  function onFontSize(e) {
    terminalFontSize.set(
      parseFontSize(/** @type {HTMLInputElement} */ (e.currentTarget).value),
    );
  }

  onMount(async () => {
    ensureSystemInfo();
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
        <label
          for="ui-scale"
          class="mb-1 flex items-center justify-between text-xs font-medium text-gray-500"
        >
          <span>Skalierung der Oberfläche</span>
          <span class="text-sm font-semibold text-gray-900 dark:text-gray-100">
            {scaleDraft} %
          </span>
        </label>
        <input
          id="ui-scale"
          type="range"
          min={UI_SCALE.min}
          max={UI_SCALE.max}
          step={UI_SCALE.step}
          value={scaleDraft}
          on:input={(e) => (scaleDraft = parseUiScale(e.currentTarget.value))}
          on:change={commitScale}
          class="w-full cursor-pointer accent-accent-600"
        />
        <div class="mt-1 flex justify-between text-xs text-gray-500">
          <span>{UI_SCALE.min} %</span>
          <span>100 %</span>
          <span>{UI_SCALE.max} %</span>
        </div>
      </div>

      <p class="text-xs text-gray-500">
        Die Fenstergröße gilt im Modus „Fenster“ (mindestens {WINDOW_SIZE.minWidth}
        × {WINDOW_SIZE.minHeight}); eigene Werte gibst du unter „Benutzerdefiniert“
        ein. Die Skalierung vergrößert oder verkleinert alle Elemente. Mit der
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
      <p class="text-xs text-gray-500">
        Gilt für neue und offene Terminals. Kopieren/Einfügen:
        <kbd>Strg</kbd>+<kbd>Umschalt</kbd>+<kbd>C</kbd> /
        <kbd>Strg</kbd>+<kbd>Umschalt</kbd>+<kbd>V</kbd>. Eine geänderte Shell
        wird erst in neuen Terminals verwendet.
      </p>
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
            Startet Nginx und die PHP-FPM-Versionen deiner Projekte.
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
            <dd class="flex min-w-0 items-center gap-1">
              <code class="truncate">{value}</code>
              <CopyButton {value} label={label} size={12} />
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
</main>
