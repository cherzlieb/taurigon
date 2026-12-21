/**
 * System-Info-Store.
 *
 * Hält die Systeminspektion modulweit vor, damit sie beim Navigieren nicht
 * verloren geht. Folgt dem "stale-while-revalidate"-Muster: gecachte Daten
 * werden sofort angezeigt, während im Hintergrund aktualisiert wird.
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";

/**
 * @typedef {object} SystemInfo
 * @property {string | null} engine_kind
 * @property {string | null} engine_mode
 * @property {string | null} engine_version
 * @property {string} distro
 * @property {boolean} selinux_enforcing
 * @property {boolean} is_ready
 */

/**
 * Die aktuellen Systeminfos (null = noch nie geladen).
 * @type {import("svelte/store").Writable<SystemInfo | null>}
 */
export const systemInfo = writable(null);
/** Läuft gerade ein Ladevorgang? */
export const systemLoading = writable(false);
/**
 * Letzter Fehler, falls vorhanden.
 * @type {import("svelte/store").Writable<string | null>}
 */
export const systemError = writable(null);

/**
 * Lädt die Systeminfo (immer frisch vom Backend).
 *
 * Zeigt nur dann den Ladezustand, wenn noch keine Daten vorhanden sind
 * (Erstladung). Bei Refresh bleiben die alten Daten sichtbar.
 */
export async function loadSystemInfo(force = false) {
  const hasData = get(systemInfo) !== null;
  // Bei erzwungenem Refresh IMMER den Ladezustand zeigen (für Button-Spinner).
  if (!hasData || force) systemLoading.set(true);
  systemError.set(null);

  try {
    const info = /** @type {SystemInfo} */ (await invoke("cmd_inspect_system"));
    systemInfo.set(info);
  } catch (e) {
    systemError.set(String(e));
  } finally {
    systemLoading.set(false);
  }
}

/**
 * Sorgt dafür, dass Daten vorhanden sind (lädt nur beim ersten Mal).
 *
 * Ideal für onMount: Beim ersten Besuch wird geladen, bei weiteren Besuchen
 * passiert nichts (Cache bleibt) – optional Hintergrund-Refresh.
 */
export async function ensureSystemInfo() {
  if (get(systemInfo) === null) {
    await loadSystemInfo();
  } else {
    // Still im Hintergrund aktualisieren (kein Ladezustand).
    loadSystemInfo();
  }
}
