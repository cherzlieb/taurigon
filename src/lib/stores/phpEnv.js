/**
 * PHP-Umgebung je Projekt: ankreuzbare Tools und eigene Containerfile-Zeilen.
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { loadProjects, loadWebStatus } from "#lib/stores/projects";
import { toast } from "#lib/stores/toast";

/**
 * @typedef {object} PhpTool
 * @property {string} id
 * @property {string} label
 * @property {string} description
 */

/**
 * Verfügbare Tools (vom Backend).
 * @type {import("svelte/store").Writable<PhpTool[]>}
 */
export const phpTools = writable([]);

/**
 * Projekte, deren Umgebung gerade gebaut wird. Liegt im Store, damit der
 * Zustand einen Seitenwechsel übersteht.
 * @type {import("svelte/store").Writable<Record<string, boolean>>}
 */
export const phpEnvSaving = writable({});

/** Lädt die Tool-Liste einmalig; nach einem Fehler erneut. */
export async function loadPhpTools() {
  if (get(phpTools).length > 0) return;
  try {
    phpTools.set(/** @type {PhpTool[]} */ (await invoke("cmd_php_tools")));
  } catch (e) {
    console.error("Tool-Liste laden fehlgeschlagen:", e);
  }
}

/**
 * Speichert die PHP-Umgebung eines Projekts und baut sie neu.
 * @param {string} name
 * @param {string[]} tools
 * @param {string} extra Eigene Containerfile-Zeilen.
 * @returns {Promise<string | null>} `null` bei Erfolg, sonst die Fehlermeldung.
 */
export async function savePhpEnv(name, tools, extra) {
  if (get(phpEnvSaving)[name]) return "Die Umgebung wird bereits gebaut.";
  phpEnvSaving.update((s) => ({ ...s, [name]: true }));
  try {
    await invoke("cmd_set_project_php_env", { name, tools, extra });
    toast.success(`PHP-Umgebung von „${name}“ gespeichert.`);
    return null;
  } catch (e) {
    console.error("PHP-Umgebung speichern fehlgeschlagen:", e);
    return String(e);
  } finally {
    // Auch nach einem Fehler neu laden – die Eingabe kann gespeichert sein.
    await Promise.all([loadProjects(), loadWebStatus()]);
    phpEnvSaving.update((s) => ({ ...s, [name]: false }));
  }
}

/**
 * Weicht die Umgebung eines Projekts vom Standard ab?
 * @param {{ tools?: string[]; containerfile_extra?: string }} project
 */
export function hasCustomPhpEnv(project) {
  return !!project.tools?.length || !!project.containerfile_extra?.trim();
}

/**
 * Überschrift einer Web-Komponente, z. B. „shop1 · PHP 8.6“.
 * @param {{ id: string; name: string; php_version?: string | null }} comp
 */
export function componentTitle(comp) {
  return comp.php_version
    ? `${comp.id.replace(/^php-/, "")} · PHP ${comp.php_version}`
    : comp.name;
}
