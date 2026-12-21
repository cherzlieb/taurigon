<script>
  import { tick } from "svelte";
  import { TriangleAlert, Trash2 } from "@lucide/svelte";
  import { activeDialog, closeDialog } from "#lib/stores/dialog";

  /** @typedef {import("#lib/stores/dialog").ActiveDialog} ActiveDialog */

  /** Fokussierbare Elemente für den Focus-Trap. */
  const FOCUSABLE =
    'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])';

  /** Zustand der optionalen Checkbox (sicherer Default: nicht angehakt). */
  let checked = false;
  /** @type {HTMLDivElement | undefined} */
  let panel;
  /** @type {HTMLButtonElement | undefined} */
  let cancelButton;
  /**
   * Element, das vor dem Öffnen den Fokus hatte (bekommt ihn danach zurück).
   * @type {HTMLElement | null}
   */
  let trigger = null;
  /** Zeitpunkt des Öffnens (für den Doppelklick-Schutz). */
  let openedAt = 0;
  /**
   * Mausaktionen so kurz nach dem Öffnen gehören noch zum Klick auf den
   * Auslöser (Doppelklick) und dürfen den Dialog weder schließen noch
   * bestätigen.
   */
  const CLICK_GUARD_MS = 400;

  $: dialog = $activeDialog;
  $: handleOpen(dialog);

  /** Button-Text: passt sich an, wenn die Option angehakt ist. */
  $: confirmText =
    checked && dialog?.option?.confirmLabel
      ? dialog.option.confirmLabel
      : (dialog?.confirmLabel ?? "OK");

  /**
   * Wird bei jedem Dialogwechsel aufgerufen: Zustand zurücksetzen, Auslöser
   * merken und „Abbrechen“ fokussieren (sicherer Default).
   * @param {ActiveDialog | null} d
   */
  async function handleOpen(d) {
    if (!d) return;
    checked = false;
    openedAt = performance.now();
    const active = document.activeElement;
    if (active instanceof HTMLElement && !panel?.contains(active)) {
      trigger = active;
    }
    await tick();
    cancelButton?.focus();
  }

  /**
   * Schließt den Dialog und gibt den Fokus an den Auslöser zurück.
   * @param {boolean} confirmed
   */
  function finish(confirmed) {
    const target = trigger;
    trigger = null;
    // Fokus zuerst zurückgeben, dann das Ergebnis liefern – so kann der
    // Aufrufer den Fokus bei Bedarf selbst weitersetzen.
    if (target?.isConnected) target.focus();
    closeDialog(confirmed ? { option: checked } : null);
  }

  /** Liegt das Öffnen noch innerhalb der Doppelklick-Schutzzeit? */
  function tooEarly() {
    return performance.now() - openedAt < CLICK_GUARD_MS;
  }

  /** Hintergrund-Klick: Abbrechen, außer direkt nach dem Öffnen. */
  function handleBackdrop() {
    if (!tooEarly()) finish(false);
  }

  /**
   * Bestätigen-Button: Mausklicks direkt nach dem Öffnen ignorieren.
   * Tastatur-Auslösung (Enter/Leertaste) hat `detail === 0` und gilt immer.
   * @param {MouseEvent} event
   */
  function handleConfirm(event) {
    if (event.detail > 0 && tooEarly()) return;
    finish(true);
  }

  /**
   * Tastatur: Escape bricht ab, Tab/Shift+Tab bleiben im Dialog.
   * @param {KeyboardEvent} event
   */
  function handleKeydown(event) {
    if (!dialog || !panel) return;

    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      finish(false);
      return;
    }

    if (event.key !== "Tab") return;
    const items = /** @type {HTMLElement[]} */ (
      Array.from(panel.querySelectorAll(FOCUSABLE))
    );
    if (items.length === 0) return;
    const first = items[0];
    const last = items[items.length - 1];
    const active = document.activeElement;
    const outside = !panel.contains(active);

    if (event.shiftKey && (active === first || outside)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (active === last || outside)) {
      event.preventDefault();
      first.focus();
    }
  }
</script>

<svelte:window on:keydown={handleKeydown} />

{#if dialog}
  <!-- Hintergrund: Klick = Abbrechen (Tastatur-Pendant ist Escape). -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-60 flex items-center justify-center bg-black/50 p-4"
    on:mousedown|self={handleBackdrop}
  >
    <div
      bind:this={panel}
      class="w-full max-w-md rounded-xl border border-gray-200 bg-white p-5
             shadow-xl dark:border-gray-800 dark:bg-gray-900"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="confirm-dialog-title"
      aria-describedby={dialog.message ? "confirm-dialog-message" : undefined}
    >
      <div class="flex items-start gap-3">
        {#if dialog.danger}
          <div
            class="flex h-9 w-9 shrink-0 items-center justify-center rounded-full
                   bg-red-600/10 text-red-600 dark:text-red-400"
            aria-hidden="true"
          >
            <TriangleAlert size={18} />
          </div>
        {/if}
        <div class="min-w-0 flex-1">
          <h3 id="confirm-dialog-title" class="font-semibold break-words">
            {dialog.title}
          </h3>
          {#if dialog.message}
            <p
              id="confirm-dialog-message"
              class="mt-1 text-sm whitespace-pre-line text-gray-600
                     dark:text-gray-400"
            >
              {dialog.message}
            </p>
          {/if}
        </div>
      </div>

      {#if dialog.option}
        <label
          class="mt-4 flex cursor-pointer items-start gap-3 rounded-lg border
                 border-gray-200 p-3 transition hover:bg-gray-50
                 dark:border-gray-800 dark:hover:bg-gray-800/50"
        >
          <input
            type="checkbox"
            bind:checked
            class="mt-0.5 h-4 w-4 shrink-0 accent-red-600"
            aria-describedby={dialog.option.hint
              ? "confirm-dialog-hint"
              : undefined}
          />
          <span class="text-sm">
            <span class="font-medium">{dialog.option.label}</span>
            {#if dialog.option.hint}
              <span
                id="confirm-dialog-hint"
                class="mt-0.5 block text-xs text-red-600 dark:text-red-400"
              >
                {dialog.option.hint}
              </span>
            {/if}
          </span>
        </label>
      {/if}

      <div class="mt-5 flex justify-end gap-2">
        <button
          bind:this={cancelButton}
          type="button"
          class="rounded-lg bg-gray-200 px-4 py-2 text-sm font-medium
                 transition hover:bg-gray-300 focus-visible:outline-2
                 focus-visible:outline-offset-2 focus-visible:outline-accent-500
                 dark:bg-gray-800 dark:hover:bg-gray-700"
          on:click={() => finish(false)}
        >
          {dialog.cancelLabel ?? "Abbrechen"}
        </button>
        <button
          type="button"
          class="flex items-center gap-2 rounded-lg px-4 py-2 text-sm
                 font-medium text-white transition focus-visible:outline-2
                 focus-visible:outline-offset-2 focus-visible:outline-accent-500
                 {dialog.danger
            ? 'bg-red-600 hover:bg-red-500'
            : 'bg-accent-600 hover:bg-accent-500'}"
          on:click={handleConfirm}
        >
          {#if dialog.danger}
            <Trash2 size={16} aria-hidden="true" />
          {/if}
          {confirmText}
        </button>
      </div>
    </div>
  </div>
{/if}
