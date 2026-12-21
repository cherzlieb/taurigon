/**
 * Datenbank-Store: verwaltet DBs pro Engine (MariaDB/Postgres).
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { confirmDialog } from "#lib/stores/dialog";

/** @typedef {"mariadb" | "postgres"} DbKind */
/** @typedef {{ name: string }} DatabaseInfo */

/**
 * Datenbanken je Engine.
 * @type {import("svelte/store").Writable<Record<DbKind, DatabaseInfo[]>>}
 */
export const databases = writable({
  mariadb: [],
  postgres: [],
});
/**
 * Verfügbarkeit (läuft der Container?) je Engine.
 * @type {import("svelte/store").Writable<Record<DbKind, boolean>>}
 */
export const dbAvailable = writable({
  mariadb: false,
  postgres: false,
});
/** Ladezustand. */
export const dbLoading = writable(false);

/** Lädt Verfügbarkeit + DB-Listen für beide Engines. */
export async function loadDatabases() {
  dbLoading.set(true);
  try {
    for (const kind of /** @type {DbKind[]} */ (["mariadb", "postgres"])) {
      const available = /** @type {boolean} */ (
        await invoke("cmd_db_available", { kind })
      );
      dbAvailable.update((a) => ({ ...a, [kind]: available }));

      if (available) {
        const list = /** @type {DatabaseInfo[]} */ (
          await invoke("cmd_db_list", { kind })
        );
        databases.update((d) => ({ ...d, [kind]: list }));
      } else {
        databases.update((d) => ({ ...d, [kind]: [] }));
      }
    }
  } catch (e) {
    console.error("DBs laden fehlgeschlagen:", e);
  } finally {
    dbLoading.set(false);
  }
}

/** Lädt nur beim ersten Mal, sonst Hintergrund-Refresh. */
export async function ensureDatabases() {
  const d = get(databases);
  if (d.mariadb.length === 0 && d.postgres.length === 0) {
    await loadDatabases();
  } else {
    loadDatabases();
  }
}

/**
 * Legt eine Datenbank an.
 * @param {DbKind} kind
 * @param {string} name
 */
export async function createDatabase(kind, name) {
  await invoke("cmd_db_create", { kind, name });
  await loadDatabases();
}

/**
 * Löscht eine Datenbank (mit Rückfrage).
 * @param {DbKind} kind
 * @param {string} name
 */
export async function dropDatabase(kind, name) {
  const result = await confirmDialog({
    title: `Datenbank „${name}“ löschen?`,
    message: "Alle Tabellen und Daten darin werden gelöscht. Dies ist unwiderruflich.",
    confirmLabel: "Löschen",
    danger: true,
  });
  if (!result) return;
  try {
    await invoke("cmd_db_drop", { kind, name });
  } catch (e) {
    console.error("Datenbank löschen fehlgeschlagen:", e);
    alert(`Datenbank konnte nicht gelöscht werden:\n${e}`);
  }
  await loadDatabases();
}

/**
 * Legt einen Benutzer an.
 * @param {DbKind} kind
 * @param {string} database
 * @param {string} user
 * @param {string} password
 */
export async function createDbUser(
  kind,
  database,
  user,
  password,
) {
  await invoke("cmd_db_create_user", { kind, database, user, password });
}
