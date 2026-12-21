/**
 * Dienste-Store.
 *
 * Hält Dienst-Metadaten und Laufzeitstatus modulweit vor. Der Zustand
 * überlebt Seitenwechsel; Aktionen (start/stop/...) aktualisieren gezielt
 * nur die betroffenen Status.
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { confirmDialog } from "#lib/stores/dialog";

/**
 * @typedef {object} ServiceInfo
 * @property {string} id
 * @property {string} name
 * @property {string} image
 * @property {number} host_port
 */

/**
 * @typedef {object} ServiceStatus
 * @property {string} id
 * @property {"running" | "stopped" | "not_found"} state
 * @property {number} host_port
 */

/**
 * Statische Dienst-Metadaten (ändern sich nie zur Laufzeit).
 * @type {import("svelte/store").Writable<ServiceInfo[]>}
 */
export const services = writable([]);
/**
 * Laufzeitstatus je Dienst-ID.
 * @type {import("svelte/store").Writable<Record<string, ServiceStatus>>}
 */
export const statuses = writable({});
/**
 * Welche Dienste gerade eine Aktion ausführen.
 * @type {import("svelte/store").Writable<Record<string, boolean>>}
 */
export const busy = writable({});
/** Erstladung läuft? */
export const servicesLoading = writable(false);
/** Läuft gerade ein manueller Status-Refresh? (für Button-Spinner) */
export const servicesRefreshing = writable(false);

/** Aktualisiert nur die Status-Infos aller Dienste (leise). */
export async function refreshStatuses() {
  servicesRefreshing.set(true);
  try {
    const list = /** @type {ServiceStatus[]} */ (
      await invoke("cmd_service_status_all")
    );
    /** @type {Record<string, ServiceStatus>} */
    const map = {};
    for (const s of list) map[s.id] = s;
    statuses.set(map);
  } catch (e) {
    console.error("Status laden fehlgeschlagen:", e);
  } finally {
    servicesRefreshing.set(false);
  }
}

/** Lädt Metadaten + Status. Zeigt Ladezustand nur bei Erstladung. */
export async function loadServices() {
  const hasData = get(services).length > 0;
  if (!hasData) servicesLoading.set(true);

  try {
    if (!hasData) {
      services.set(
        /** @type {ServiceInfo[]} */ (await invoke("cmd_list_services")),
      );
    }
    await refreshStatuses();
  } catch (e) {
    console.error("Dienste laden fehlgeschlagen:", e);
  } finally {
    servicesLoading.set(false);
  }
}

/** Sorgt dafür, dass Daten vorhanden sind (Erstladung) + Hintergrund-Refresh. */
export async function ensureServices() {
  if (get(services).length === 0) {
    await loadServices();
  } else {
    // Metadaten sind da → nur Status leise aktualisieren.
    refreshStatuses();
  }
}

/**
 * Setzt den Busy-Zustand eines Dienstes.
 * @param {string} id
 * @param {boolean} value
 */
function setBusy(id, value) {
  busy.update((b) => ({ ...b, [id]: value }));
}

/**
 * Führt start/stop/restart aus und aktualisiert danach den Status.
 * @param {string} id
 * @param {"start" | "stop" | "restart"} action
 */
export async function serviceAction(
  id,
  action,
) {
  setBusy(id, true);
  try {
    await invoke(`cmd_${action}_service`, { serviceId: id });
    await refreshStatuses();
  } catch (e) {
    console.error(`${action} fehlgeschlagen:`, e);
    alert(`Fehler: ${e}`);
  } finally {
    setBusy(id, false);
  }
}

/**
 * Entfernt einen Dienst (mit Rückfrage, optional inkl. Daten).
 * @param {string} id
 * @param {string} name
 */
export async function removeService(id, name) {
  const result = await confirmDialog({
    title: `Dienst „${name}“ entfernen?`,
    message:
      "Der Container wird entfernt. Persistente Daten bleiben erhalten, " +
      "sofern du sie nicht ausdrücklich mitlöschst.",
    confirmLabel: "Entfernen",
    danger: true,
    option: {
      label: "Persistente Daten ebenfalls löschen",
      hint: "Unwiderruflich – die gespeicherten Daten gehen verloren.",
      confirmLabel: "Entfernen inkl. Daten",
    },
  });
  if (!result) return;
  const alsoData = result.option;

  setBusy(id, true);
  try {
    await invoke("cmd_remove_service", { serviceId: id, deleteData: alsoData });
    await refreshStatuses();
  } catch (e) {
    console.error("Entfernen fehlgeschlagen:", e);
    alert(`Fehler: ${e}`);
  } finally {
    setBusy(id, false);
  }
}
