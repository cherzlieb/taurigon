<script>
  import { tick } from "svelte";
  import { Pencil, Check, X, RotateCw } from "@lucide/svelte";
  import { parsePort, PORT_MIN, PORT_MAX } from "#lib/stores/port";

  /**
   * Aktueller (effektiver) Port.
   * @type {number}
   */
  export let port;
  /**
   * Name des Dienstes – für Screenreader-Labels.
   * @type {string}
   */
  export let label;
  /**
   * Eindeutige ID für Eingabefeld, Hinweis und Fehlermeldung.
   * @type {string}
   */
  export let id;
  /**
   * Läuft eine andere Aktion, die das Ändern verbietet? Sperrt den
   * Stift-Button und – bei offenem Editor – das Speichern.
   */
  export let disabled = false;
  /** Beschriftung vor dem Port (z. B. „HTTPS-Port“). */
  export let caption = "Port";
  /**
   * Speichert den neuen Port; liefert `null` bei Erfolg, sonst die
   * Fehlermeldung (wird unter dem Feld angezeigt).
   * @type {(port: number) => Promise<string | null>}
   */
  export let onSave;

  const HINT =
    "Ein bestehender Container wird dafür neu erstellt (und ggf. neu " +
    "gestartet), Daten bleiben erhalten.";
  const LOCKED_HINT =
    "Speichern ist möglich, sobald die laufende Aktion abgeschlossen ist.";

  let editing = false;
  let saving = false;
  /** @type {number | null} */
  let value = null;
  /** @type {string | null} */
  let error = null;
  /** @type {HTMLInputElement | undefined} */
  let input;
  /** @type {HTMLButtonElement | undefined} */
  let editButton;

  $: hintId = `${id}-hint`;
  $: errorId = `${id}-error`;
  $: showError = !!error && !saving;
  $: saveLocked = saving || disabled;

  async function startEdit() {
    if (disabled) return;
    value = port;
    error = null;
    editing = true;
    await tick();
    input?.focus();
    input?.select();
  }

  async function stopEdit() {
    editing = false;
    error = null;
    await tick();
    editButton?.focus();
  }

  /**
   * Zeigt eine Fehlermeldung unter dem Feld an und fokussiert das Feld.
   * Die Meldung wird kurz entfernt, damit Screenreader auch eine
   * wiederholte, gleichlautende Meldung erneut ansagen.
   * @param {string} message
   */
  async function showFieldError(message) {
    error = null;
    await tick();
    error = message;
    await tick();
    input?.focus();
  }

  async function save() {
    if (saveLocked) return;
    const result = parsePort(value);
    if (!result.ok) {
      await showFieldError(result.error);
      return;
    }
    if (result.port === port) {
      await stopEdit();
      return;
    }
    error = null;
    saving = true;
    const message = await onSave(result.port);
    saving = false;
    if (message === null) {
      await stopEdit();
    } else {
      await showFieldError(message);
    }
  }

  /** Sobald der Nutzer tippt, erscheint wieder der normale Hinweis. */
  function handleInput() {
    error = null;
  }

  /** @param {KeyboardEvent} e */
  function handleKeydown(e) {
    if (e.key === "Enter") {
      e.preventDefault();
      save();
    } else if (e.key === "Escape") {
      e.preventDefault();
      if (!saving) stopEdit();
    }
  }
</script>

{#if editing}
  <div class="mt-1 flex flex-col gap-1">
    <div class="flex items-center gap-1.5">
      <label for={id} class="text-xs text-gray-500">
        {caption}<span class="sr-only"> für {label}</span>
      </label>
      <input
        {id}
        bind:this={input}
        bind:value
        type="number"
        min={PORT_MIN}
        max={PORT_MAX}
        step="1"
        disabled={saving}
        aria-invalid={showError ? "true" : undefined}
        aria-describedby={showError ? errorId : hintId}
        class="h-7 w-24 rounded-md border bg-white px-2 text-xs outline-hidden
               transition focus:border-accent-500 disabled:opacity-50
               dark:bg-gray-800 {showError
          ? 'border-status-stopped'
          : 'border-gray-300 dark:border-gray-700'}"
        on:input={handleInput}
        on:keydown={handleKeydown}
      />
      <button
        type="button"
        class="flex h-7 w-7 items-center justify-center rounded-md
               bg-status-running/10 text-status-running transition
               hover:bg-status-running/20 disabled:opacity-50"
        on:click={save}
        disabled={saveLocked}
        aria-label="{caption} speichern"
        title="Speichern (Enter)"
      >
        {#if saving}
          <RotateCw size={14} class="animate-spin" />
        {:else}
          <Check size={14} />
        {/if}
      </button>
      <button
        type="button"
        class="flex h-7 w-7 items-center justify-center rounded-md
               bg-gray-200 transition hover:bg-gray-300 disabled:opacity-50
               dark:bg-gray-800 dark:hover:bg-gray-700"
        on:click={stopEdit}
        disabled={saving}
        aria-label="Bearbeiten abbrechen"
        title="Abbrechen (Escape)"
      >
        <X size={14} />
      </button>
    </div>
    {#if showError}
      <p
        id={errorId}
        class="text-xs whitespace-pre-line text-red-600 dark:text-red-400"
        role="alert"
      >{error}</p>
    {:else}
      <p id={hintId} class="text-xs text-gray-500" aria-live="polite">
        {#if saving}
          Wird neu erstellt …
        {:else if disabled}
          {LOCKED_HINT}
        {:else}
          {HINT}
        {/if}
      </p>
    {/if}
  </div>
{:else}
  <p class="flex items-center gap-1 text-xs text-gray-500">
    {caption} {port}
    <button
      type="button"
      bind:this={editButton}
      class="flex h-5 w-5 items-center justify-center rounded transition
             hover:bg-gray-200 hover:text-gray-700 disabled:opacity-50
             dark:hover:bg-gray-800 dark:hover:text-gray-300"
      on:click={startEdit}
      {disabled}
      aria-label="{caption} von {label} ändern"
      title="{caption} ändern – {HINT}"
    >
      <Pencil size={12} />
    </button>
  </p>
{/if}
