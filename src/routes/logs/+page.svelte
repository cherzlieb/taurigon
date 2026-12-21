<script>
  import { onMount, onDestroy, tick } from "svelte";
  import { RotateCw, ScrollText, Search } from "@lucide/svelte";
  import Select from "#lib/components/Select.svelte";
  import StatusBadge from "#lib/components/StatusBadge.svelte";
  import CopyButton from "#lib/components/CopyButton.svelte";
  import EmptyState from "#lib/components/EmptyState.svelte";
  import { terminalColors } from "#lib/stores/terminalColors";
  import {
    services,
    statuses,
    webComponents,
    ensureServices,
    loadWebComponents,
    fetchLogs,
  } from "#lib/stores/services";
  import {
    mergeLogs,
    filterEntries,
    formatTime,
    entriesToText,
  } from "#lib/stores/logs";

  /** Schlüssel der gemerkten Auswahl in localStorage. */
  const STORAGE_KEY = "logSources";
  /** Aktualisierungsintervall im Live-Modus (ms). */
  const LIVE_INTERVAL = 3000;
  /** Mehr Zeilen werden nicht gerendert (die neuesten bleiben). */
  const MAX_LINES = 2000;
  /** Farben je Quelle (stabil nach Position in der Quellenliste). */
  const COLORS = [
    "text-sky-500",
    "text-emerald-500",
    "text-amber-500",
    "text-fuchsia-500",
    "text-rose-500",
    "text-cyan-500",
    "text-lime-500",
    "text-violet-500",
    "text-orange-500",
    "text-teal-500",
  ];

  const tailOptions = ["100", "200", "500", "1000"].map((n) => ({
    value: n,
    label: `${n} Zeilen`,
  }));

  /**
   * Alle möglichen Log-Quellen (Datendienste + Web-Stack).
   * @type {{ id: string; label: string; group: string; state: string; color: string }[]}
   */
  $: sources = [
    ...$services.map((s) => ({
      id: s.id,
      label: s.name,
      group: "Dienste",
      state: $statuses[s.id]?.state ?? "not_found",
    })),
    ...$webComponents.map((c) => ({
      id: c.id,
      label: c.name,
      group: "Web-Stack",
      state: c.state,
    })),
  ].map((s, i) => ({ ...s, color: COLORS[i % COLORS.length] }));

  $: labels = Object.fromEntries(sources.map((s) => [s.id, s.label]));
  $: colors = Object.fromEntries(sources.map((s) => [s.id, s.color]));
  $: groups = [...new Set(sources.map((s) => s.group))];

  // ---- Auswahl -------------------------------------------------------------

  /** @type {Record<string, boolean>} */
  let selected = {};
  let initialized = false;

  // Nur existierende Container liefern Logs.
  $: activeIds = sources
    .filter((s) => selected[s.id] && s.state !== "not_found")
    .map((s) => s.id);
  $: activeKey = activeIds.join(",");

  function persist() {
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify(Object.keys(selected).filter((id) => selected[id])),
      );
    } catch {
      // Nicht schlimm: die Auswahl geht dann nur beim Neustart verloren.
    }
  }

  /** @param {string} id */
  function toggle(id) {
    selected = { ...selected, [id]: !selected[id] };
    persist();
  }

  /** @param {(s: (typeof sources)[number]) => boolean} pick */
  function selectWhere(pick) {
    selected = Object.fromEntries(sources.filter(pick).map((s) => [s.id, true]));
    persist();
  }

  /** Gemerkte Auswahl laden; beim ersten Besuch alle laufenden Quellen. */
  function initSelection() {
    /** @type {string[] | null} */
    let saved = null;
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      const parsed = raw ? JSON.parse(raw) : null;
      if (Array.isArray(parsed)) saved = parsed.filter((x) => typeof x === "string");
    } catch {
      saved = null;
    }
    selected = saved
      ? Object.fromEntries(saved.map((id) => [id, true]))
      : Object.fromEntries(
          sources.filter((s) => s.state === "running").map((s) => [s.id, true]),
        );
    initialized = true;
  }

  // ---- Laden ---------------------------------------------------------------

  let tail = "200";
  let query = "";
  let loading = false;
  let live = false;
  /** @type {{ id: string; text: string }[]} */
  let loaded = [];
  /** Fehlermeldung je Quelle. */
  /** @type {Record<string, string>} */
  let errors = {};
  let requestId = 0;
  /** Klebt die Ansicht am Ende, solange der Nutzer nicht hochscrollt. */
  let stick = true;
  /** @type {HTMLDivElement | undefined} */
  let box;
  /** @type {ReturnType<typeof setInterval> | undefined} */
  let timer;

  /**
   * Lädt die Logs aller aktiven Quellen.
   * @param {boolean} [silent] Ohne Lade-Anzeige (Live-Modus).
   */
  async function refresh(silent = false) {
    const mine = ++requestId;
    if (!silent) loading = true;
    const ids = activeIds;
    const results = await Promise.all(
      ids.map(async (id) => {
        try {
          return { id, text: await fetchLogs(id, Number(tail)), error: "" };
        } catch (e) {
          return { id, text: "", error: String(e) };
        }
      }),
    );
    // Eine neuere Anfrage hat übernommen.
    if (mine !== requestId) return;
    loaded = results.map(({ id, text }) => ({ id, text }));
    errors = Object.fromEntries(
      results.filter((r) => r.error).map((r) => [r.id, r.error]),
    );
    loading = false;
    await tick();
    if (stick && box) box.scrollTop = box.scrollHeight;
  }

  // Bei geänderter Auswahl oder Zeilenzahl neu laden. `activeKey` und `tail`
  // stehen nur hier, damit Svelte sie als Abhängigkeiten erkennt.
  $: if (initialized) refresh(false, activeKey, tail);

  /** @param {boolean} on */
  function setupLive(on) {
    clearInterval(timer);
    if (on) {
      timer = setInterval(() => {
        if (!loading && !document.hidden) refresh(true);
      }, LIVE_INTERVAL);
    }
  }
  $: setupLive(live);

  function onScroll() {
    if (box) stick = box.scrollTop + box.clientHeight >= box.scrollHeight - 24;
  }

  // ---- Anzeige -------------------------------------------------------------

  $: merged = mergeLogs(loaded);
  $: visible = filterEntries(merged, query).slice(-MAX_LINES);
  $: copyText = entriesToText(visible, labels);
  $: errorList = Object.entries(errors);

  onMount(async () => {
    await Promise.all([ensureServices(), loadWebComponents()]);
    initSelection();
  });

  onDestroy(() => clearInterval(timer));
</script>

<main class="mx-auto flex h-full max-w-6xl flex-col px-8 py-8">
  <header class="mb-5 flex items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold tracking-tight">Logs</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Ausgaben mehrerer Container zeitlich zusammengeführt
      </p>
    </div>
    <div class="flex shrink-0 items-center gap-3">
      <label class="flex cursor-pointer items-center gap-2 text-sm text-gray-500">
        <input
          type="checkbox"
          class="h-4 w-4 cursor-pointer accent-accent-600"
          bind:checked={live}
        />
        Live
      </label>
      <div class="w-36"><Select options={tailOptions} bind:value={tail} /></div>
      <button
        class="flex items-center gap-2 rounded-lg bg-gray-200 px-3 py-2 text-sm
               font-medium transition hover:bg-gray-300 disabled:opacity-50
               dark:bg-gray-800 dark:hover:bg-gray-700"
        on:click={() => refresh()}
        disabled={loading || activeIds.length === 0}
      >
        <RotateCw size={15} class={loading ? "animate-spin" : ""} />
        Aktualisieren
      </button>
    </div>
  </header>

  <!-- Quellen auswählen -->
  <section
    class="mb-4 rounded-xl border border-gray-200 bg-white p-4
           dark:border-gray-800 dark:bg-gray-900"
    aria-label="Log-Quellen"
  >
    <div class="mb-3 flex items-center justify-between gap-3">
      <p class="text-sm font-medium">
        Quellen
        <span class="font-normal text-gray-500">
          · {activeIds.length} ausgewählt
        </span>
      </p>
      <div class="flex items-center gap-1 text-xs">
        <button
          class="rounded-md px-2 py-1 text-gray-500 transition hover:bg-gray-100
                 dark:hover:bg-gray-800"
          on:click={() => selectWhere((s) => s.state === "running")}
        >
          Laufende
        </button>
        <button
          class="rounded-md px-2 py-1 text-gray-500 transition hover:bg-gray-100
                 dark:hover:bg-gray-800"
          on:click={() => selectWhere((s) => s.state !== "not_found")}
        >
          Alle
        </button>
        <button
          class="rounded-md px-2 py-1 text-gray-500 transition hover:bg-gray-100
                 dark:hover:bg-gray-800"
          on:click={() => selectWhere(() => false)}
        >
          Keine
        </button>
      </div>
    </div>

    {#if sources.length === 0}
      <p class="text-sm text-gray-500">Quellen werden geladen …</p>
    {:else}
      <div class="space-y-2">
        {#each groups as group (group)}
          <div class="flex flex-wrap items-center gap-2">
            <span class="w-20 shrink-0 text-xs text-gray-500">{group}</span>
            {#each sources.filter((s) => s.group === group) as s (s.id)}
              {@const exists = s.state !== "not_found"}
              {@const on = !!selected[s.id] && exists}
              <button
                class="flex items-center gap-2 rounded-lg border px-2.5 py-1.5
                       text-sm transition disabled:cursor-not-allowed
                       disabled:opacity-40
                       {on
                  ? 'border-accent-500 bg-accent-600/10'
                  : 'border-gray-200 hover:bg-gray-100 dark:border-gray-700 dark:hover:bg-gray-800'}"
                on:click={() => toggle(s.id)}
                disabled={!exists}
                aria-pressed={on}
                title={exists ? "" : "Container ist nicht erstellt"}
              >
                <StatusBadge state={s.state} dotOnly />
                <span class={on ? `${s.color} font-medium` : ""}>{s.label}</span>
              </button>
            {/each}
          </div>
        {/each}
      </div>
    {/if}
  </section>

  <!-- Suche + Kopieren -->
  <div class="mb-3 flex items-center gap-2">
    <div class="relative flex-1">
      <Search
        size={15}
        class="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-gray-400"
      />
      <input
        type="search"
        bind:value={query}
        placeholder="In den Logs suchen …"
        aria-label="In den Logs suchen"
        class="h-10 w-full rounded-lg border border-gray-300 bg-white pr-3
               pl-9 text-sm outline-hidden focus:border-accent-500
               dark:border-gray-700 dark:bg-gray-800"
      />
    </div>
    <span class="text-xs text-gray-500">
      {visible.length}
      {visible.length === 1 ? "Zeile" : "Zeilen"}
    </span>
    <CopyButton value={copyText} label="Logs" size={16} />
  </div>

  {#each errorList as [id, message] (id)}
    <p class="mb-2 text-xs text-status-stopped">
      {labels[id] ?? id}: {message}
    </p>
  {/each}

  <!-- Ausgabe -->
  {#if activeIds.length === 0}
    <EmptyState
      title={initialized ? "Keine Quelle ausgewählt" : "Wird geladen …"}
      text="Wähle oben einen oder mehrere Container aus, um ihre Logs zu sehen."
    >
      <svelte:fragment slot="icon"><ScrollText size={36} /></svelte:fragment>
    </EmptyState>
  {:else}
    <div
      bind:this={box}
      on:scroll={onScroll}
      class="min-h-48 flex-1 overflow-auto rounded-xl border border-gray-200
             py-2 font-mono text-xs leading-relaxed dark:border-gray-800"
      style="background: {$terminalColors.background}; color: {$terminalColors.foreground}"
    >
      {#each visible as e, i (i)}
        <div class="flex gap-3 px-3 py-0.5 hover:bg-current/5">
          <span class="shrink-0 text-gray-500">{formatTime(e.ts)}</span>
          <span class="w-28 shrink-0 truncate {colors[e.source] ?? ''}">
            {labels[e.source] ?? e.source}
          </span>
          <span class="min-w-0 break-all whitespace-pre-wrap">{e.text}</span>
        </div>
      {:else}
        <p class="px-3 py-2 text-gray-500">
          {#if loading}
            Wird geladen …
          {:else if query.trim()}
            Keine Treffer für „{query}“.
          {:else}
            Keine Log-Ausgabe.
          {/if}
        </p>
      {/each}
    </div>
  {/if}
</main>
