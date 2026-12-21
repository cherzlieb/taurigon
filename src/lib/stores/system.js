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
 * @property {string[]} available_engines Nutzbare Engines ("podman" | "docker").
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

/**
 * Speicherorte der App-Daten (nur Anzeige).
 * @typedef {object} AppPaths
 * @property {string} projects
 * @property {string} nginx_conf
 * @property {string} database
 */

/**
 * Lädt die Speicherorte der App-Daten.
 * @returns {Promise<AppPaths>}
 */
export async function fetchAppPaths() {
  return /** @type {AppPaths} */ (await invoke("cmd_app_paths"));
}

/**
 * Lädt die auf dem System nutzbaren Shells.
 * @returns {Promise<string[]>}
 */
export async function fetchShells() {
  return /** @type {string[]} */ (await invoke("cmd_available_shells"));
}

/**
 * Liest die gespeicherte Engine-Vorliebe.
 * @returns {Promise<"auto" | "podman" | "docker">}
 */
export async function fetchEnginePreference() {
  return /** @type {"auto" | "podman" | "docker"} */ (
    await invoke("cmd_get_engine_preference")
  );
}

/**
 * Speichert die Engine-Vorliebe; das Backend inspiziert das System neu.
 * @param {"auto" | "podman" | "docker"} engine
 */
export async function setEnginePreference(engine) {
  const info = /** @type {SystemInfo} */ (
    await invoke("cmd_set_engine_preference", { engine })
  );
  systemInfo.set(info);
}
