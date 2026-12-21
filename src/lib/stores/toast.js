/**
 * Toast-Store: kurze, nicht blockierende Meldungen (ersetzt `alert()`).
 *
 * Die Komponente `Toaster.svelte` ist einmal global im Layout eingebunden.
 * Store-Funktionen melden Ergebnisse einfach per
 *
 *   toast.error("Start fehlgeschlagen: …");
 *   toast.success("Kopiert");
 */
import { writable } from "svelte/store";

/** @typedef {"success" | "error" | "info"} ToastKind */

/**
 * @typedef {object} Toast
 * @property {number} id Eindeutige Kennung (für Keyed-Each und Schließen).
 * @property {ToastKind} kind
 * @property {string} message
 */

/** Anzeigedauer in ms; Fehler bleiben länger stehen. */
const DURATION = { success: 3000, info: 4000, error: 8000 };
/** Maximal gleichzeitig sichtbare Toasts (ältere fallen heraus). */
const MAX_VISIBLE = 4;

/**
 * Aktuell sichtbare Toasts (älteste zuerst).
 * @type {import("svelte/store").Writable<Toast[]>}
 */
export const toasts = writable([]);

let nextId = 1;
/** @type {Map<number, ReturnType<typeof setTimeout>>} */
const timers = new Map();

/**
 * Entfernt einen Toast (manuell oder nach Ablauf der Zeit).
 * @param {number} id
 */
export function dismissToast(id) {
  const timer = timers.get(id);
  if (timer !== undefined) clearTimeout(timer);
  timers.delete(id);
  toasts.update((list) => list.filter((t) => t.id !== id));
}

/**
 * Zeigt einen Toast an.
 * @param {ToastKind} kind
 * @param {string} message
 * @returns {number} Die ID des Toasts.
 */
function show(kind, message) {
  const id = nextId++;
  toasts.update((list) => {
    const next = [...list, { id, kind, message }];
    // Überzählige (älteste) Toasts verwerfen, samt Timer.
    for (const dropped of next.splice(0, Math.max(0, next.length - MAX_VISIBLE))) {
      const timer = timers.get(dropped.id);
      if (timer !== undefined) clearTimeout(timer);
      timers.delete(dropped.id);
    }
    return next;
  });
  timers.set(
    id,
    setTimeout(() => dismissToast(id), DURATION[kind]),
  );
  return id;
}

export const toast = {
  /** @param {string} message */
  success: (message) => show("success", message),
  /** @param {string} message */
  error: (message) => show("error", message),
  /** @param {string} message */
  info: (message) => show("info", message),
};

/**
 * Formatiert einen Fehler (Tauri liefert meist einen String) für die Anzeige.
 * @param {string} prefix Kontext, z. B. „Start fehlgeschlagen“.
 * @param {unknown} error
 */
export function errorText(prefix, error) {
  return `${prefix}: ${String(error)}`;
}
