/**
 * SSL-Store: Status von mkcert/lokaler CA und HTTPS pro Projekt.
 *
 * Die reinen Hilfsfunktionen oben (URL bauen, Zustand ableiten) sind ohne
 * Tauri testbar (siehe ssl.test.js); die Tauri-Aufrufe stehen darunter.
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { toast, errorText } from "./toast.js";

/**
 * @typedef {object} SslStatus
 * @property {boolean} mkcert_available Ist `mkcert` im PATH?
 * @property {string | null} mkcert_version z. B. „v1.4.4“.
 * @property {string | null} ca_root Ordner der lokalen CA (`mkcert -CAROOT`).
 * @property {boolean} ca_installed Liegt die CA im Trust-Store?
 * @property {boolean} [is_wsl] Läuft Taurigon unter WSL (Browser unter Windows)?
 * @property {string | null} [windows_ca_command] Befehl zum manuellen
 *   Eintragen (`certutil.exe …`); nur Anzeigetext zum Kopieren.
 * @property {boolean | null} [windows_ca_installed] Liegt die CA im
 *   Windows-Speicher? `null` = nicht prüfbar.
 * @property {string | null} [windows_ca_blocked_reason] Warum das automatische
 *   Eintragen nicht möglich ist; `null` = möglich.
 * @property {string | null} [ca_thumbprint] Fingerabdruck der CA
 *   (z. B. „CFDD34AB 5CF1A3F5 …“) zum Abgleich mit dem Windows-Dialog.
 */

/** @typedef {"unknown" | "missing" | "no_ca" | "ready"} SslState */

/** Standard-Port des HTTPS-Proxys (nur Anzeige, bis das Backend antwortet). */
export const DEFAULT_HTTPS_PORT = 8443;

/** Befehl, der die lokale CA in den Trust-Store einträgt. */
export const CA_INSTALL_COMMAND = "mkcert -install";

/**
 * Installationsbefehle für mkcert je Distribution (zum Kopieren).
 * `libnss3-tools` liefert `certutil` für Firefox/Chromium.
 */
export const MKCERT_INSTALL_COMMANDS = [
  { distro: "Debian / Ubuntu", command: "sudo apt install mkcert libnss3-tools" },
  { distro: "Fedora", command: "sudo dnf install mkcert" },
  { distro: "Arch", command: "sudo pacman -S mkcert" },
];

/**
 * Leitet den Anzeigezustand aus dem Backend-Status ab.
 * @param {SslStatus | null | undefined} status
 * @returns {SslState}
 */
export function sslState(status) {
  if (!status) return "unknown";
  if (!status.mkcert_available) return "missing";
  if (!status.ca_installed) return "no_ca";
  return "ready";
}

/** Kurztexte je Zustand. */
export const SSL_STATE_LABELS = {
  unknown: "Status unbekannt",
  missing: "mkcert fehlt",
  no_ca: "CA nicht installiert",
  ready: "Bereit",
};

/** @typedef {"installed" | "missing" | "unknown"} WindowsCaState */

/** Kurztexte zum Windows-Zertifikatsspeicher. */
export const WINDOWS_CA_LABELS = {
  installed: "In Windows eingetragen",
  missing: "Noch nicht in Windows eingetragen",
  unknown: "Nicht prüfbar",
};

/**
 * Anzeige für die CA im Windows-Zertifikatsspeicher (nur unter WSL relevant).
 * - `show`: Unterabschnitt zeigen (WSL und CA in Linux installiert).
 * - `state`: aus `windows_ca_installed` (true/false/null).
 * - `command`: Befehl zum manuellen Ausführen, `null` wenn keiner vorliegt.
 * - `blockedReason`: Warum das automatische Eintragen nicht geht.
 * - `thumbprint`: Fingerabdruck der CA.
 * - `canInstall`: Button anbieten (sichtbar, nicht blockiert, noch nicht
 *   eingetragen).
 * @param {SslStatus | null | undefined} status
 * @returns {{ show: boolean; state: WindowsCaState; command: string | null; blockedReason: string | null; thumbprint: string | null; canInstall: boolean }}
 */
export function windowsCaView(status) {
  const show = Boolean(status?.is_wsl && status?.ca_installed);
  const installed = status?.windows_ca_installed;
  /** @type {WindowsCaState} */
  const state =
    installed === true ? "installed" : installed === false ? "missing" : "unknown";
  const command = status?.windows_ca_command || null;
  const blockedReason = status?.windows_ca_blocked_reason || null;
  const thumbprint = status?.ca_thumbprint || null;
  const canInstall = show && blockedReason === null && installed !== true;
  return { show, state, command, blockedReason, thumbprint, canInstall };
}

/**
 * Erklärt, warum HTTPS (noch) nicht aktiviert werden kann; `null` = bereit.
 * @param {SslState} state
 * @returns {string | null}
 */
export function httpsBlockedReason(state) {
  switch (state) {
    case "ready":
      return null;
    case "missing":
      return "Für HTTPS wird mkcert benötigt. Installiere es zuerst (siehe Einstellungen → HTTPS / SSL).";
    case "no_ca":
      return "Die lokale mkcert-CA ist noch nicht installiert. Das geht mit einem Klick unter Einstellungen → HTTPS / SSL.";
    default:
      return "Der SSL-Status konnte nicht ermittelt werden. Prüfe ihn unter Einstellungen → HTTPS / SSL.";
  }
}

/**
 * Baut die Projekt-URL. Der Port wird weggelassen, wenn er unbekannt ist
 * oder dem Standard des Protokolls entspricht (80 bzw. 443).
 * @param {string} domain z. B. „shop.localhost“
 * @param {{ https?: boolean; port?: number | null }} [options]
 * @returns {string}
 */
export function projectUrl(domain, { https = false, port = null } = {}) {
  const scheme = https ? "https" : "http";
  const standard = https ? 443 : 80;
  const suffix = port && port !== standard ? `:${port}` : "";
  return `${scheme}://${domain}${suffix}`;
}

/**
 * Ersetzt ein Projekt (gleiche ID) in der Liste; unbekannte IDs ändern
 * nichts.
 * @template {{ id: number }} T
 * @param {T[]} list
 * @param {T} updated
 * @returns {T[]}
 */
export function replaceProject(list, updated) {
  return list.map((p) => (p.id === updated.id ? updated : p));
}

// ---------------------------------------------------------------------------
// Tauri-Aufrufe
// ---------------------------------------------------------------------------

/**
 * Letzter bekannter Status (`null` = noch nie geladen).
 * @type {import("svelte/store").Writable<SslStatus | null>}
 */
export const sslStatus = writable(null);
/** Läuft gerade eine Statusprüfung? */
export const sslLoading = writable(false);
/**
 * Fehler der letzten Prüfung.
 * @type {import("svelte/store").Writable<string | null>}
 */
export const sslError = writable(null);
/** Läuft gerade das Eintragen der CA in Windows? */
export const windowsCaBusy = writable(false);
/**
 * Projekte, deren HTTPS gerade umgeschaltet wird (nach Name).
 * @type {import("svelte/store").Writable<Record<string, boolean>>}
 */
export const httpsBusy = writable({});

/**
 * Fragt den Status beim Backend ab.
 * @param {{ refresh?: boolean }} [options] `refresh: true` umgeht den
 *   Backend-Cache (für „Status erneut prüfen“).
 */
export async function loadSslStatus({ refresh = false } = {}) {
  sslLoading.set(true);
  sslError.set(null);
  try {
    const result = refresh
      ? await invoke("cmd_ssl_status", { refresh: true })
      : await invoke("cmd_ssl_status");
    sslStatus.set(/** @type {SslStatus} */ (result));
  } catch (e) {
    console.error("SSL-Status laden fehlgeschlagen:", e);
    sslError.set(String(e));
  } finally {
    sslLoading.set(false);
  }
}

/**
 * Trägt die CA in den Windows-Zertifikatsspeicher ein (Backend ruft certutil
 * auf; Windows zeigt dabei einen Bestätigungsdialog, bis zu 120 s). Bei Erfolg
 * wird der neue Status übernommen. Erfolg und Fehler werden als Toast
 * gemeldet; Doppelklicks werden ignoriert, solange ein Aufruf läuft.
 * @returns {Promise<boolean>} `true` bei Erfolg.
 */
export async function installWindowsCa() {
  if (get(windowsCaBusy)) return false;
  windowsCaBusy.set(true);
  try {
    const status = /** @type {SslStatus} */ (await invoke("cmd_install_windows_ca"));
    sslStatus.set(status);
    sslError.set(null);
    toast.success(
      "Die CA ist in Windows eingetragen. Starte den Browser jetzt komplett neu (alle Fenster schließen).",
    );
    return true;
  } catch (e) {
    console.error("Windows-CA eintragen fehlgeschlagen:", e);
    toast.error(errorText("CA konnte nicht in Windows eingetragen werden", e));
    return false;
  } finally {
    windowsCaBusy.set(false);
  }
}

/** Lädt beim ersten Mal, danach still im Hintergrund. */
export async function ensureSslStatus() {
  if (get(sslStatus) === null) {
    await loadSslStatus();
  } else {
    loadSslStatus();
  }
}

/**
 * Schaltet HTTPS für ein Projekt um. Liefert das aktualisierte Projekt
 * (oder `null` bei Fehler); Erfolg und Fehler werden als Toast gemeldet.
 * @param {string} name Projektname.
 * @param {boolean} enable
 * @returns {Promise<import("./projects.js").Project | null>}
 */
export async function setProjectHttps(name, enable) {
  if (get(httpsBusy)[name]) return null;
  httpsBusy.update((b) => ({ ...b, [name]: true }));
  try {
    const project = /** @type {import("./projects.js").Project} */ (
      await invoke(
        enable ? "cmd_project_enable_https" : "cmd_project_disable_https",
        { name },
      )
    );
    toast.success(
      enable
        ? `HTTPS für „${name}“ aktiviert.`
        : `HTTPS für „${name}“ deaktiviert.`,
    );
    return project;
  } catch (e) {
    console.error("HTTPS umschalten fehlgeschlagen:", e);
    toast.error(
      errorText(
        enable
          ? "HTTPS konnte nicht aktiviert werden"
          : "HTTPS konnte nicht deaktiviert werden",
        e,
      ),
    );
    return null;
  } finally {
    httpsBusy.update((b) => ({ ...b, [name]: false }));
  }
}
