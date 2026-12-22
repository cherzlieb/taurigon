/**
 * Projekt-Store: hält die Projektliste modulweit vor.
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { confirmDialog } from "#lib/stores/dialog";
import { toast, errorText } from "#lib/stores/toast";
import { projectUrl } from "#lib/stores/ssl";
import { openTerminal } from "#lib/stores/terminals";

/**
 * @typedef {object} Project
 * @property {number} id
 * @property {string} name
 * @property {string} domain
 * @property {string} project_type
 * @property {string | null} php_version
 * @property {string} path
 * @property {string} created_at
 * @property {boolean} [https] Ist HTTPS (Zertifikat) aktiv?
 * @property {string[]} [tools] Tools der PHP-Umgebung.
 * @property {string} [containerfile_extra] Eigene Containerfile-Zeilen.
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
  // Das Backend normalisiert den Namen (trim, Kleinschreibung).
  const project = /** @type {Project} */ (
    await invoke("cmd_create_project", { name, projectType, phpVersion })
  );
  await loadProjects();
  // Läuft der Webserver, neue vHost-Config sofort aktiv machen.
  if (get(webRunning)) {
    await invoke("cmd_reload_web", { created: project.name }).catch((e) => {
      console.error("Reload nach Anlegen fehlgeschlagen:", e);
      toast.error(errorText("Webserver nicht vollständig aktualisiert", e));
    });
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
    toast.error(errorText("Projekt konnte nicht gelöscht werden", e));
  }
  // Liste in jedem Fall neu laden – auch ein Teilerfolg soll sichtbar sein.
  await loadProjects();
}

/**
 * Löscht mehrere Projekte nach einer gemeinsamen Rückfrage (optional inkl.
 * Dateien). Fehler bei einzelnen Projekten brechen den Rest nicht ab; am Ende
 * gibt es eine Zusammenfassung.
 * @param {{ id: number; name: string }[]} items
 * @returns {Promise<boolean>} `true`, wenn gelöscht wurde (nicht abgebrochen).
 */
export async function deleteProjects(items) {
  if (items.length === 0) return false;
  const preview = items
    .slice(0, 5)
    .map((p) => `„${p.name}“`)
    .join(", ");
  const more = items.length > 5 ? ` und ${items.length - 5} weitere` : "";
  const result = await confirmDialog({
    title: `${items.length} Projekte löschen?`,
    message:
      `${preview}${more} werden aus der Liste entfernt. Die Projektdateien ` +
      "bleiben erhalten, sofern du sie nicht ausdrücklich mitlöschst.",
    confirmLabel: `${items.length} Projekte löschen`,
    danger: true,
    option: {
      label: "Projektdateien ebenfalls löschen",
      hint: "Unwiderruflich – die Projektordner werden gelöscht.",
      confirmLabel: `${items.length} Projekte inkl. Dateien löschen`,
    },
  });
  if (!result) return false;

  /** @type {string[]} */
  const failed = [];
  for (const { id, name } of items) {
    try {
      await invoke("cmd_delete_project", { id, deleteFiles: result.option });
    } catch (e) {
      console.error(`Projekt ${name} löschen fehlgeschlagen:`, e);
      failed.push(name);
    }
  }
  // Liste in jedem Fall neu laden – auch ein Teilerfolg soll sichtbar sein.
  await loadProjects();

  const done = items.length - failed.length;
  if (failed.length === 0) {
    toast.success(`${done} Projekte gelöscht.`);
  } else {
    toast.error(
      `${done} von ${items.length} Projekten gelöscht. Fehlgeschlagen: ${failed.join(", ")}`,
    );
  }
  return true;
}

/**
 * Ist die Seite eines Projekts erreichbar? Der Webserver muss laufen, bei
 * PHP-Projekten zusätzlich der eigene Container.
 * @param {{ name: string; project_type: string }} project
 * @param {boolean} proxyRunning
 * @param {{ id: string; state: string }[]} components Web-Komponenten.
 */
export function isProjectOnline(project, proxyRunning, components) {
  if (!proxyRunning) return false;
  if (project.project_type !== "php") return true;
  return components.some(
    (c) => c.id === `php-${project.name}` && c.state === "running",
  );
}

/**
 * Filtert Projekte nach Name oder Domain (Groß-/Kleinschreibung egal).
 * Ein leerer Suchtext liefert alle Projekte.
 * @param {Project[]} list
 * @param {string} query
 * @returns {Project[]}
 */
export function filterProjects(list, query) {
  const q = query.trim().toLowerCase();
  if (!q) return list;
  return list.filter(
    (p) => p.name.toLowerCase().includes(q) || p.domain.toLowerCase().includes(q),
  );
}

/**
 * Ändert die PHP-Version eines Projekts (Backend lädt die Web-Konfiguration
 * neu) und aktualisiert die Liste.
 * @param {number} id
 * @param {string} phpVersion
 * @returns {Promise<boolean>} `true` bei Erfolg.
 */
export async function updateProjectPhp(id, phpVersion) {
  try {
    await invoke("cmd_update_project_php", { id, phpVersion });
    toast.success(`PHP-Version auf ${phpVersion} gesetzt.`);
    return true;
  } catch (e) {
    console.error("PHP-Version ändern fehlgeschlagen:", e);
    toast.error(errorText("PHP-Version konnte nicht geändert werden", e));
    return false;
  } finally {
    // Auch nach einem Fehler neu laden – die Version kann gespeichert sein.
    await loadProjects();
  }
}

/**
 * Öffnet im Terminal-Dock eine Shell im PHP-Container eines Projekts.
 * @param {Project} project
 */
export async function openContainerShell(project) {
  try {
    const command = /** @type {string} */ (
      await invoke("cmd_project_shell_command", { name: project.name })
    );
    openTerminal(`${project.name} (PHP)`, project.path, { command });
  } catch (e) {
    toast.error(errorText("Container-Terminal konnte nicht geöffnet werden", e));
  }
}

/**
 * Öffnet den Projektordner im Dateimanager.
 * @param {number} id
 */
export async function openProjectFolder(id) {
  try {
    await invoke("cmd_open_project_folder", { id });
  } catch (e) {
    toast.error(errorText("Ordner konnte nicht geöffnet werden", e));
  }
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
    toast.error(errorText("Editor konnte nicht geöffnet werden", e));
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

/**
 * Effektiver HTTPS-Port des Nginx-Proxys (`null`, solange unbekannt).
 * @type {import("svelte/store").Writable<number | null>}
 */
export const proxyHttpsPort = writable(null);

/**
 * Fragt den effektiven HTTPS-Port des Proxys ab.
 * @returns {Promise<number | null>}
 */
export async function loadProxyHttpsPort() {
  try {
    const port = /** @type {number} */ (await invoke("cmd_proxy_https_port"));
    proxyHttpsPort.set(port);
    return port;
  } catch (e) {
    console.error("HTTPS-Port laden fehlgeschlagen:", e);
    return null;
  }
}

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
  } catch (e) {
    toast.error(errorText("Web-Start fehlgeschlagen", e));
  } finally {
    // Auch nach einem Fehler: der Proxy kann trotzdem laufen.
    await loadWebStatus();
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
    toast.error(errorText("Web-Stopp fehlgeschlagen", e));
  } finally {
    webBusy.set(false);
  }
}

/**
 * Öffnet ein Projekt im Browser (startet Web bei Bedarf).
 * @param {string} domain
 * @param {boolean} [https] Über HTTPS öffnen (Projekt hat HTTPS aktiv).
 */
export async function openProject(domain, https = false) {
  try {
    // Sicherstellen, dass der Web-Stack läuft.
    if (!get(webRunning)) {
      await startWeb();
    }
    /** @type {number} */
    let port;
    if (https) {
      port = /** @type {number} */ (await invoke("cmd_proxy_https_port"));
      proxyHttpsPort.set(port);
    } else {
      port = /** @type {number} */ (await invoke("cmd_proxy_port"));
      proxyPort.set(port);
    }
    await invoke("cmd_open_url", { url: projectUrl(domain, { https, port }) });
  } catch (e) {
    toast.error(errorText("Projekt konnte nicht geöffnet werden", e));
  }
}
