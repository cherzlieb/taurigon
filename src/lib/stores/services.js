/**
 * Dienste-Store.
 *
 * Hält Dienst-Metadaten und Laufzeitstatus modulweit vor. Der Zustand
 * überlebt Seitenwechsel; Aktionen (start/stop/...) aktualisieren gezielt
 * nur die betroffenen Status.
 */
import { writable, derived, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { confirmDialog } from "#lib/stores/dialog";
import { toast, errorText } from "#lib/stores/toast";
import { portErrorText } from "#lib/stores/port";
import {
  webBusy,
  loadWebStatus,
  loadProxyPort,
  loadProxyHttpsPort,
} from "#lib/stores/projects";

/**
 * Ist in einer Busy-Map mindestens ein Eintrag aktiv?
 * @param {Record<string, boolean>} map
 */
function anyBusy(map) {
  return Object.values(map).some(Boolean);
}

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
 * Welche Dienste gerade eine Aktion ausführen (Start/Stopp/Neustart/
 * Entfernen). Port-Änderungen stehen separat in `servicePortSaving`.
 * @type {import("svelte/store").Writable<Record<string, boolean>>}
 */
export const busy = writable({});
/**
 * Bei welchen Diensten gerade der Port geändert wird.
 * @type {import("svelte/store").Writable<Record<string, boolean>>}
 */
export const servicePortSaving = writable({});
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
 * Ist ein Dienst gesperrt (eigene Aktion oder Port-Änderung läuft)?
 * @param {string} id
 */
function isServiceLocked(id) {
  return !!get(busy)[id] || !!get(servicePortSaving)[id];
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
  if (isServiceLocked(id)) return;
  setBusy(id, true);
  try {
    await invoke(`cmd_${action}_service`, { serviceId: id });
    await refreshStatuses();
  } catch (e) {
    console.error(`${action} fehlgeschlagen:`, e);
    toast.error(errorText("Aktion fehlgeschlagen", e));
  } finally {
    setBusy(id, false);
  }
}

/** Läuft gerade „Alle starten/stoppen“? */
export const bulkBusy = writable(false);

/**
 * Startet bzw. stoppt alle Datendienste nacheinander, die dafür in Frage
 * kommen (Start: nicht laufende, Stopp: laufende).
 * @param {"start" | "stop"} action
 */
export async function bulkServiceAction(action) {
  if (get(bulkBusy)) return;
  bulkBusy.set(true);
  try {
    const states = get(statuses);
    const wanted = action === "start" ? "running" : "stopped";
    for (const svc of get(services)) {
      const running = states[svc.id]?.state === "running";
      // Start: alles außer „läuft“; Stopp: nur „läuft“.
      if ((wanted === "running") === running) continue;
      await serviceAction(svc.id, action);
    }
  } finally {
    bulkBusy.set(false);
  }
}

/**
 * Entfernt einen Dienst (mit Rückfrage, optional inkl. Daten).
 * @param {string} id
 * @param {string} name
 */
export async function removeService(id, name) {
  if (isServiceLocked(id)) return;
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
  // Während der Rückfrage kann eine Port-Änderung begonnen haben.
  if (!result || isServiceLocked(id)) return;
  const alsoData = result.option;

  setBusy(id, true);
  try {
    await invoke("cmd_remove_service", { serviceId: id, deleteData: alsoData });
    await refreshStatuses();
  } catch (e) {
    console.error("Entfernen fehlgeschlagen:", e);
    toast.error(errorText("Entfernen fehlgeschlagen", e));
  } finally {
    setBusy(id, false);
  }
}

// ---------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------

/** Lädt die Dienst-Metadaten neu (z. B. nach einer Port-Änderung). */
async function reloadServiceList() {
  try {
    services.set(
      /** @type {ServiceInfo[]} */ (await invoke("cmd_list_services")),
    );
  } catch (e) {
    console.error("Dienste laden fehlgeschlagen:", e);
  }
}

/**
 * Lädt alles neu, was eine Port-Änderung oder ein Entfernen betreffen kann:
 * Dienste (inkl. Ports), deren Status, Web-Komponenten, Web-Status und
 * Proxy-Port.
 */
export async function refreshAll() {
  await Promise.all([
    reloadServiceList().then(refreshStatuses),
    loadWebComponents(),
    loadWebStatus(),
    loadProxyPort(),
    loadProxyHttpsPort(),
  ]);
}

/** Meldung, wenn bereits eine andere Port-Änderung läuft. */
const PORT_CHANGE_RUNNING =
  "Es läuft bereits eine Port-Änderung. Bitte kurz warten.";
/** Meldung, wenn für den Eintrag gerade eine andere Aktion läuft. */
const ENTRY_BUSY =
  "Für diesen Eintrag läuft gerade eine andere Aktion. Bitte kurz warten.";

/**
 * Setzt den Port-Speichern-Zustand eines Dienstes.
 * @param {string} id
 * @param {boolean} value
 */
function setPortSaving(id, value) {
  servicePortSaving.update((s) => ({ ...s, [id]: value }));
}

/**
 * Ändert den Host-Port eines Datendienstes. Das Backend prüft, ob der Port
 * frei ist, erzeugt den Container neu und startet ihn wieder, falls er lief.
 * @param {string} id
 * @param {number} port
 * @returns {Promise<string | null>} `null` bei Erfolg, sonst die Fehlermeldung.
 */
export async function setServicePort(id, port) {
  if (get(portChangeBusy)) return PORT_CHANGE_RUNNING;
  if (get(busy)[id]) return ENTRY_BUSY;
  setPortSaving(id, true);
  try {
    await invoke("cmd_set_service_port", { serviceId: id, port });
    return null;
  } catch (e) {
    console.error("Port ändern fehlgeschlagen:", e);
    return portErrorText(e);
  } finally {
    // Auch nach einem Fehler neu laden – ein Teilerfolg soll sichtbar sein.
    await refreshAll();
    setPortSaving(id, false);
  }
}

// ---------------------------------------------------------------------------
// Web-Stack (Nginx-Proxy + PHP-FPM)
// ---------------------------------------------------------------------------

/**
 * @typedef {object} WebComponent
 * @property {string} id `proxy` oder `php-<projekt>`; die Liste liefert das
 *   Backend.
 * @property {string} name
 * @property {"running" | "stopped" | "not_found"} state
 * @property {number | null} host_port Nur beim Proxy gesetzt.
 * @property {string} image Container-Image.
 * @property {number} project_count Projekte, die die Komponente nutzen
 *   (Proxy: alle, PHP-FPM: 1).
 * @property {string | null} php_version Nur bei PHP-Containern gesetzt.
 */

/** @type {import("svelte/store").Writable<WebComponent[]>} */
export const webComponents = writable([]);
/**
 * Welche Web-Komponenten gerade entfernt werden.
 * @type {import("svelte/store").Writable<Record<string, boolean>>}
 */
export const webComponentBusy = writable({});
/** Wird gerade der Proxy-Port geändert? */
export const proxyPortSaving = writable(false);
/** Erstladung der Web-Komponenten läuft? */
export const webComponentsLoading = writable(false);

/**
 * Läuft irgendeine Port-Änderung (Dienst oder Proxy)? Solange das so ist,
 * kann keine weitere Port-Änderung begonnen oder gespeichert werden.
 */
export const portChangeBusy = derived(
  [servicePortSaving, proxyPortSaving],
  ([$servicePortSaving, $proxyPortSaving]) =>
    $proxyPortSaving || anyBusy($servicePortSaving),
);

/**
 * Ist irgendeine Web-Komponente beschäftigt (Entfernen oder Proxy-Port)?
 * Solange das so ist, ist Start/Stopp des Web-Stacks gesperrt.
 */
export const anyWebComponentBusy = derived(
  [webComponentBusy, proxyPortSaving],
  ([$webComponentBusy, $proxyPortSaving]) =>
    $proxyPortSaving || anyBusy($webComponentBusy),
);

/** Ist Start/Stopp des Web-Stacks gerade gesperrt? */
export const webStackLocked = derived(
  [webBusy, anyWebComponentBusy],
  ([$webBusy, $anyWebComponentBusy]) => $webBusy || $anyWebComponentBusy,
);

/**
 * Setzt den Busy-Zustand einer Web-Komponente.
 * @param {string} id
 * @param {boolean} value
 */
function setWebBusy(id, value) {
  webComponentBusy.update((b) => ({ ...b, [id]: value }));
}

/**
 * Darf eine Web-Komponente gerade nicht entfernt werden? (Web-Stack startet/
 * stoppt, sie wird bereits entfernt oder – beim Proxy – ihr Port geändert.)
 * @param {string} id
 */
function isWebComponentLocked(id) {
  return (
    get(webBusy) ||
    !!get(webComponentBusy)[id] ||
    (id === "proxy" && get(proxyPortSaving))
  );
}

/** Lädt die Web-Komponenten (Ladezustand nur bei Erstladung). */
export async function loadWebComponents() {
  const hasData = get(webComponents).length > 0;
  if (!hasData) webComponentsLoading.set(true);
  try {
    webComponents.set(
      /** @type {WebComponent[]} */ (await invoke("cmd_list_web_components")),
    );
  } catch (e) {
    console.error("Web-Komponenten laden fehlgeschlagen:", e);
  } finally {
    webComponentsLoading.set(false);
  }
}

/**
 * Ändert den Host-Port des Nginx-Proxys (Container wird neu erstellt).
 * @param {number} port
 * @returns {Promise<string | null>} `null` bei Erfolg, sonst die Fehlermeldung.
 */
export async function setProxyPort(port) {
  if (get(portChangeBusy)) return PORT_CHANGE_RUNNING;
  if (get(webBusy) || get(webComponentBusy).proxy) return ENTRY_BUSY;
  proxyPortSaving.set(true);
  try {
    await invoke("cmd_set_proxy_port", { port });
    return null;
  } catch (e) {
    console.error("Proxy-Port ändern fehlgeschlagen:", e);
    return portErrorText(e);
  } finally {
    await refreshAll();
    proxyPortSaving.set(false);
  }
}

/**
 * Ändert den HTTPS-Port des Nginx-Proxys (Port-Schlüssel `proxy_https`).
 * Nutzt dieselbe Sperre wie der HTTP-Port, da beides den Proxy-Container
 * neu erstellt.
 * @param {number} port
 * @returns {Promise<string | null>} `null` bei Erfolg, sonst die Fehlermeldung.
 */
export async function setProxyHttpsPort(port) {
  if (get(portChangeBusy)) return PORT_CHANGE_RUNNING;
  if (get(webBusy) || get(webComponentBusy).proxy) return ENTRY_BUSY;
  proxyPortSaving.set(true);
  try {
    await invoke("cmd_set_proxy_https_port", { port });
    return null;
  } catch (e) {
    console.error("HTTPS-Port ändern fehlgeschlagen:", e);
    return portErrorText(e);
  } finally {
    await refreshAll();
    proxyPortSaving.set(false);
  }
}

/** Anzeigetext je Aktion (für Fehlermeldungen). */
const WEB_ACTION_LABEL = {
  start: "Start",
  stop: "Stopp",
  restart: "Neustart",
};

/**
 * Startet, stoppt oder startet eine einzelne Web-Komponente neu und lädt
 * danach alle abhängigen Daten neu.
 * @param {string} id
 * @param {"start" | "stop" | "restart"} action
 */
export async function webComponentAction(id, action) {
  if (isWebComponentLocked(id)) return;
  setWebBusy(id, true);
  try {
    await invoke(`cmd_${action}_web_component`, { id });
  } catch (e) {
    console.error(`${action} fehlgeschlagen:`, e);
    toast.error(errorText(`${WEB_ACTION_LABEL[action]} fehlgeschlagen`, e));
  } finally {
    await refreshAll();
    setWebBusy(id, false);
  }
}

/**
 * Liest die letzten Log-Zeilen eines Containers.
 * @param {string} id Dienst-Kennung (`mariadb` …) oder Web-Komponente (`proxy`, `php-shop` …).
 * @param {number} [tail]
 * @returns {Promise<string>}
 */
export async function fetchLogs(id, tail = 200) {
  return /** @type {string} */ (await invoke("cmd_container_logs", { id, tail }));
}

/**
 * Entfernt den Container einer Web-Komponente (mit Rückfrage).
 * @param {string} id
 * @param {string} name
 */
export async function removeWebComponent(id, name) {
  if (isWebComponentLocked(id)) return;
  const impact =
    id === "proxy"
      ? "Alle .localhost-Seiten sind bis zum nächsten Start des Web-Stacks " +
        "nicht erreichbar."
      : "Die Seite dieses Projekts ist bis zum nächsten Start des Web-Stacks " +
        "nicht erreichbar.";
  const result = await confirmDialog({
    title: `„${name}“ entfernen?`,
    message:
      `Der Container wird entfernt. ${impact} ` +
      "Projekt- und Konfigurationsdateien bleiben erhalten.",
    confirmLabel: "Entfernen",
    danger: true,
  });
  // Während der Rückfrage kann eine andere Aktion begonnen haben.
  if (!result || isWebComponentLocked(id)) return;

  setWebBusy(id, true);
  try {
    await invoke("cmd_remove_web_component", { id });
  } catch (e) {
    console.error("Entfernen fehlgeschlagen:", e);
    toast.error(errorText("Entfernen fehlgeschlagen", e));
  } finally {
    await refreshAll();
    setWebBusy(id, false);
  }
}
