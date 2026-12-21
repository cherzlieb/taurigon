/**
 * App-Start-Verhalten: Autostart und Hintergrund-Refresh.
 *
 * Wird einmal vom Layout angestoßen, sobald die Container-Engine bereit ist.
 */
import { get } from "svelte/store";
import { autostartServices, autostartWeb, refreshInterval } from "./settings.js";
import { autostartServiceIds } from "./preferences.js";
import {
  services,
  statuses,
  loadServices,
  serviceAction,
  refreshStatuses,
  anyWebComponentBusy,
  bulkBusy,
} from "./services.js";
import { webRunning, webBusy, loadWebStatus, startWeb } from "./projects.js";

/** Wurde der Autostart in dieser App-Sitzung schon ausgeführt? */
let autostarted = false;

/**
 * Startet – je nach Einstellung – gestoppte Dienste und den Webserver.
 * Läuft pro App-Sitzung höchstens einmal.
 */
export async function runAutostart() {
  if (autostarted) return;
  autostarted = true;

  if (get(autostartServices)) {
    await loadServices();
    for (const id of autostartServiceIds(get(services), get(statuses))) {
      await serviceAction(id, "start");
    }
  }
  if (get(autostartWeb)) {
    await loadWebStatus();
    if (!get(webRunning)) await startWeb();
  }
}

/**
 * Aktualisiert Dienst- und Webserver-Status im Hintergrund.
 * Pausiert, solange das Fenster verborgen ist oder eine Aktion läuft.
 */
export async function backgroundRefresh() {
  if (typeof document !== "undefined" && document.hidden) return;
  if (get(bulkBusy) || get(webBusy) || get(anyWebComponentBusy)) return;
  await Promise.all([refreshStatuses(), loadWebStatus()]);
}

/**
 * Startet den periodischen Refresh passend zur Einstellung.
 * @returns {() => void} Stopp-Funktion.
 */
export function startBackgroundRefresh() {
  /** @type {ReturnType<typeof setInterval> | undefined} */
  let timer;
  const unsubscribe = refreshInterval.subscribe((seconds) => {
    clearInterval(timer);
    timer = seconds > 0 ? setInterval(backgroundRefresh, seconds * 1000) : undefined;
  });
  return () => {
    unsubscribe();
    clearInterval(timer);
  };
}
