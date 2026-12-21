/**
 * Projekt-Store: hält die Projektliste modulweit vor.
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { confirmDialog } from "#lib/stores/dialog";

/**
 * @typedef {object} Project
 * @property {number} id
 * @property {string} name
 * @property {string} domain
 * @property {string} project_type
 * @property {string | null} php_version
 * @property {string} path
 * @property {string} created_at
 */

/** @type {import("svelte/store").Writable<Project[]>} */
export const projects = writable([]);
export const projectsLoading = writable(false);

/** Lädt die Projektliste (Ladezustand nur bei Erstladung). */
export async function loadProjects() {
  const hasData = get(projects).length > 0;
  if (!hasData) projectsLoading.set(true);
  try {
    projects.set(/** @type {Project[]} */ (await invoke("cmd_list_projects")));
  } catch (e) {
    console.error("Projekte laden fehlgeschlagen:", e);
  } finally {
    projectsLoading.set(false);
  }
}


/**
 * Verfügbare PHP-Versionen (vom Backend, neueste zuerst). Bleibt leer, wenn
 * das Laden fehlschlägt – dann lassen sich nur statische Projekte anlegen.
 * @type {import("svelte/store").Writable<import("#lib/stores/php").PhpVersion[]>}
 */
export const phpVersions = writable([]);
/** Werden die PHP-Versionen gerade geladen? */
export const phpVersionsLoading = writable(false);

/** @type {Promise<void> | null} */
let phpVersionsRequest = null;

/**
 * Lädt die PHP-Versionen einmalig. Nach einem Fehler wird beim nächsten
 * Aufruf erneut versucht; parallele Aufrufe teilen sich eine Anfrage.
 * @returns {Promise<void>}
 */
export function loadPhpVersions() {
  if (get(phpVersions).length > 0) return Promise.resolve();
  if (phpVersionsRequest) return phpVersionsRequest;
  phpVersionsLoading.set(true);
  phpVersionsRequest = (async () => {
    try {
      const list = await invoke("cmd_php_versions");
      phpVersions.set(
        Array.isArray(list)
          ? /** @type {import("#lib/stores/php").PhpVersion[]} */ (list)
          : [],
      );
    } catch (e) {
      console.error("PHP-Versionen laden fehlgeschlagen:", e);
      phpVersions.set([]);
    } finally {
      phpVersionsLoading.set(false);
      phpVersionsRequest = null;
    }
  })();
  return phpVersionsRequest;
}

/** Lädt nur beim ersten Mal, danach Hintergrund-Refresh. */
export async function ensureProjects() {
  if (get(projects).length === 0) {
    await loadProjects();
  } else {
    loadProjects();
  }
}

/**
 * Legt ein Projekt an, aktualisiert die Liste und lädt vHosts neu.
 * @param {string} name
 * @param {string} projectType
 * @param {string | null} phpVersion
 */
export async function createProject(
  name,
  projectType,
  phpVersion,
) {
  await invoke("cmd_create_project", {
    name,
    projectType,
    phpVersion,
  });
  await loadProjects();
  // Läuft der Webserver, neue vHost-Config sofort aktiv machen.
  if (get(webRunning)) {
    await invoke("cmd_reload_web").catch((e) =>
      console.error("Reload nach Anlegen fehlgeschlagen:", e),
    );
  }
}

/**
 * Löscht ein Projekt (mit Rückfrage, optional inkl. Dateien).
 * @param {number} id
 * @param {string} name
 */
export async function deleteProject(id, name) {
  const result = await confirmDialog({
    title: `Projekt „${name}“ löschen?`,
    message:
      "Das Projekt wird aus der Liste entfernt. Die Projektdateien bleiben " +
      "erhalten, sofern du sie nicht ausdrücklich mitlöschst.",
    confirmLabel: "Löschen",
    danger: true,
    option: {
      label: "Projektdateien ebenfalls löschen",
      hint: "Unwiderruflich – der Projektordner wird gelöscht.",
      confirmLabel: "Löschen inkl. Dateien",
    },
  });
  if (!result) return;

  try {
    await invoke("cmd_delete_project", { id, deleteFiles: result.option });
  } catch (e) {
    console.error("Projekt löschen fehlgeschlagen:", e);
    alert(`Projekt konnte nicht gelöscht werden:\n${e}`);
  }
  // Liste in jedem Fall neu laden – auch ein Teilerfolg soll sichtbar sein.
  await loadProjects();
}

/**
 * Öffnet ein Projekt im konfigurierten Editor.
 * @param {string} path
 * @param {string} editorCommand
 */
export async function openInEditor(path, editorCommand) {
  try {
    await invoke("cmd_open_in_editor", { path, editorCommand });
  } catch (e) {
    alert(`Editor konnte nicht geöffnet werden:\n${e}`);
  }
}

/** Läuft der Web-Proxy? */
export const webRunning = writable(false);
/** Web-Aktion in Arbeit? */
export const webBusy = writable(false);
/**
 * Effektiver Port des Nginx-Proxys (`null`, solange unbekannt).
 * @type {import("svelte/store").Writable<number | null>}
 */
export const proxyPort = writable(null);

/** Fragt den effektiven Proxy-Port ab. */
export async function loadProxyPort() {
  try {
    proxyPort.set(/** @type {number} */ (await invoke("cmd_proxy_port")));
  } catch (e) {
    console.error("Proxy-Port laden fehlgeschlagen:", e);
  }
}

/** Fragt den Web-Status ab. */
export async function loadWebStatus() {
  try {
    webRunning.set(/** @type {boolean} */ (await invoke("cmd_web_status")));
  } catch (e) {
    console.error("Web-Status fehlgeschlagen:", e);
  }
}

/** Startet die Web-Umgebung. */
export async function startWeb() {
  webBusy.set(true);
  try {
    await invoke("cmd_start_web");
    await loadWebStatus();
  } catch (e) {
    alert(`Web-Start fehlgeschlagen:\n${e}`);
  } finally {
    webBusy.set(false);
  }
}

/** Stoppt die Web-Umgebung. */
export async function stopWeb() {
  webBusy.set(true);
  try {
    await invoke("cmd_stop_web");
    await loadWebStatus();
  } catch (e) {
    alert(`Web-Stopp fehlgeschlagen:\n${e}`);
  } finally {
    webBusy.set(false);
  }
}

/**
 * Öffnet ein Projekt im Browser (startet Web bei Bedarf).
 * @param {string} domain
 */
export async function openProject(domain) {
  try {
    // Sicherstellen, dass der Web-Stack läuft.
    if (!get(webRunning)) {
      await startWeb();
    }
    const port = /** @type {number} */ (await invoke("cmd_proxy_port"));
    proxyPort.set(port);
    await invoke("cmd_open_url", { url: `http://${domain}:${port}` });
  } catch (e) {
    alert(`Projekt konnte nicht geöffnet werden:\n${e}`);
  }
}
