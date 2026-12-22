/**
 * SSL-Store: Status der lokalen CA und HTTPS pro Projekt.
 *
 * Die reinen Hilfsfunktionen oben (URL bauen, Zustand ableiten) sind ohne
 * Tauri testbar (siehe ssl.test.js); die Tauri-Aufrufe stehen darunter.
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { toast, errorText } from "./toast.js";

/**
 * @typedef {object} SslStatus
 * @property {string | null} ca_root Ordner der lokalen CA.
 * @property {string | null} [ca_error] Warum die CA nicht geladen werden konnte.
 * @property {boolean | null} [system_trusted] CA im Linux-Systemspeicher?
 *   `null` = nicht prüfbar.
 * @property {boolean | null} [nss_trusted] CA in den NSS-Datenbanken
 *   (Chrome/Firefox unter Linux)? `null` = nicht prüfbar.
 * @property {boolean} [nss_tool_available] Ist `certutil` installiert?
 * @property {string | null} [trust_command] Terminal-Befehl für den
 *   Systemspeicher.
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

/** @typedef {"unknown" | "untrusted" | "ready"} SslState */

/** Standard-Port des HTTPS-Proxys (nur Anzeige, bis das Backend antwortet). */
export const DEFAULT_HTTPS_PORT = 8443;

/**
 * Pakete mit `certutil` (NSS) je Distribution (zum Kopieren).
 */
export const NSS_TOOL_COMMANDS = [
  { distro: "Debian / Ubuntu", command: "sudo apt install libnss3-tools" },
  { distro: "Fedora", command: "sudo dnf install nss-tools" },
  { distro: "Arch", command: "sudo pacman -S nss" },
];

/**
 * Leitet den Anzeigezustand aus dem Backend-Status ab. „Bereit“ heißt: Der
 * Browser vertraut der CA. Unter WSL zählt dafür der Windows-Speicher.
 * @param {SslStatus | null | undefined} status
 * @returns {SslState}
 */
export function sslState(status) {
  if (!status?.ca_root) return "unknown";
  const trusted = status.is_wsl
    ? status.windows_ca_installed === true
    : status.system_trusted === true || status.nss_trusted === true;
  return trusted ? "ready" : "untrusted";
}

/** Kurztexte je Zustand. */
export const SSL_STATE_LABELS = {
  unknown: "Status unbekannt",
  untrusted: "CA noch nicht eingetragen",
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
 * - `show`: Unterabschnitt zeigen (WSL und CA vorhanden).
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
  const show = Boolean(status?.is_wsl && status?.ca_root);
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
 * Erklärt, warum HTTPS nicht aktiviert werden kann; `null` = möglich.
 * @param {SslState} state
 * @returns {string | null}
 */
export function httpsBlockedReason(state) {
  return state === "unknown"
    ? "Der SSL-Status konnte nicht ermittelt werden. Prüfe ihn unter Einstellungen → HTTPS / SSL."
    : null;
}

/**
 * Hinweis, wenn HTTPS geht, der Browser aber noch warnen wird.
 * @param {SslState} state
 * @returns {string | null}
 */
export function httpsTrustHint(state) {
  return state === "untrusted"
    ? "Der Browser warnt noch: Trage die lokale CA unter Einstellungen → HTTPS / SSL ein."
    : null;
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
/** Läuft gerade das Eintragen der CA in die NSS-Datenbanken? */
export const nssCaBusy = writable(false);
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

/**
 * Trägt die CA in die NSS-Datenbanken (Chrome/Firefox unter Linux) ein.
 * @returns {Promise<boolean>} `true` bei Erfolg.
 */
export async function installNssCa() {
  if (get(nssCaBusy)) return false;
  nssCaBusy.set(true);
  try {
    const status = /** @type {SslStatus} */ (await invoke("cmd_install_nss_ca"));
    sslStatus.set(status);
    sslError.set(null);
    toast.success("Die CA ist eingetragen. Starte den Browser neu.");
    return true;
  } catch (e) {
    console.error("NSS-CA eintragen fehlgeschlagen:", e);
    toast.error(errorText("CA konnte nicht für die Browser eingetragen werden", e));
    return false;
  } finally {
    nssCaBusy.set(false);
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
