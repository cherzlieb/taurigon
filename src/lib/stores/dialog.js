/**
 * Dialog-Store: Bestätigungsdialoge mit Promise-API.
 *
 * Die Komponente `ConfirmDialog.svelte` ist einmal global im Layout
 * eingebunden und zeigt den jeweils aktiven Dialog an. Store-Funktionen
 * können so linear bleiben:
 *
 *   const r = await confirmDialog({ title: "…", danger: true });
 *   if (!r) return; // abgebrochen
 */
import { writable, get } from "svelte/store";

/**
 * Optionale Checkbox im Dialog (z. B. „Daten ebenfalls löschen“).
 * @typedef {object} ConfirmOption
 * @property {string} label Beschriftung der Checkbox.
 * @property {string} [hint] Hinweis unter der Beschriftung (z. B. „Unwiderruflich“).
 * @property {string} [confirmLabel] Button-Text, solange die Checkbox angehakt ist.
 */

/**
 * @typedef {object} ConfirmRequest
 * @property {string} title Überschrift des Dialogs.
 * @property {string} [message] Erläuterung unter der Überschrift.
 * @property {string} [confirmLabel] Text des Bestätigen-Buttons (Standard: „OK“).
 * @property {string} [cancelLabel] Text des Abbrechen-Buttons (Standard: „Abbrechen“).
 * @property {boolean} [danger] Destruktive Aktion → roter Bestätigen-Button.
 * @property {ConfirmOption} [option] Optionale Checkbox (standardmäßig nicht angehakt).
 */

/** @typedef {{ option: boolean }} ConfirmResult */

/**
 * Aktiver Dialog inkl. Resolver der wartenden Promise.
 * @typedef {ConfirmRequest & { resolve: (result: ConfirmResult | null) => void }} ActiveDialog
 */

/**
 * Der aktuell angezeigte Dialog (oder `null`).
 * @type {import("svelte/store").Writable<ActiveDialog | null>}
 */
export const activeDialog = writable(null);

/**
 * Öffnet einen Bestätigungsdialog.
 * @param {ConfirmRequest} request
 * @returns {Promise<ConfirmResult | null>} `null` bei Abbruch, sonst das Ergebnis.
 */
export function confirmDialog(request) {
  return new Promise((resolve) => {
    // Ist schon ein Dialog offen, gilt dieser als abgebrochen.
    get(activeDialog)?.resolve(null);
    activeDialog.set({ ...request, resolve });
  });
}

/**
 * Schließt den aktiven Dialog und liefert das Ergebnis an den Aufrufer.
 * @param {ConfirmResult | null} result `null` = Abbruch.
 */
export function closeDialog(result) {
  const current = get(activeDialog);
  if (!current) return;
  activeDialog.set(null);
  current.resolve(result);
}
