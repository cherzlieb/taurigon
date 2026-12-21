/**
 * Datenbank-Store: verwaltet DBs pro Engine (MariaDB/Postgres).
 */
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { confirmDialog } from "#lib/stores/dialog";
import { toast, errorText } from "#lib/stores/toast";
import { connectionString } from "#lib/stores/credentials";

/** @typedef {"mariadb" | "postgres"} DbKind */
/** @typedef {{ name: string }} DatabaseInfo */

/** Alle unterstützten Engines (Reihenfolge = Anzeige). */
/** @type {DbKind[]} */
export const DB_KINDS = ["mariadb", "postgres"];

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
/**
 * Lädt gerade (Verfügbarkeit + Liste) je Engine.
 * @type {import("svelte/store").Writable<Record<DbKind, boolean>>}
 */
export const dbLoadingKind = writable({
  mariadb: false,
  postgres: false,
});
/**
 * Hat die Engine schon einmal geladen? Verhindert, dass vor der Erstladung
 * „Dienst nicht gestartet“ aufblitzt.
 * @type {import("svelte/store").Writable<Record<DbKind, boolean>>}
 */
export const dbLoaded = writable({
  mariadb: false,
  postgres: false,
});
/**
 * Letzter Ladefehler je Engine (`null` = keiner), z. B. wenn der Container
 * gerade erst gestartet wurde und noch nicht antwortet.
 * @type {import("svelte/store").Writable<Record<DbKind, string | null>>}
 */
export const dbError = writable({
  mariadb: null,
  postgres: null,
});

/**
 * Setzt ein Feld einer Pro-Engine-Map.
 * @template T
 * @param {import("svelte/store").Writable<Record<DbKind, T>>} store
 * @param {DbKind} kind
 * @param {T} value
 */
function setKind(store, kind, value) {
  store.update((m) => ({ ...m, [kind]: value }));
}

/**
 * Lädt Verfügbarkeit + Datenbankliste einer Engine.
 * @param {DbKind} kind
 */
export async function loadEngine(kind) {
  setKind(dbLoadingKind, kind, true);
  try {
    const available = /** @type {boolean} */ (
      await invoke("cmd_db_available", { kind })
    );
    setKind(dbAvailable, kind, available);

    if (available) {
      try {
        const list = /** @type {DatabaseInfo[]} */ (
          await invoke("cmd_db_list", { kind })
        );
        setKind(databases, kind, list);
        setKind(dbError, kind, null);
      } catch (e) {
        // Container läuft, antwortet aber (noch) nicht.
        console.error(`DBs (${kind}) laden fehlgeschlagen:`, e);
        setKind(dbError, kind, String(e));
      }
    } else {
      setKind(databases, kind, []);
      setKind(dbError, kind, null);
    }
  } catch (e) {
    console.error(`Status (${kind}) laden fehlgeschlagen:`, e);
    setKind(dbError, kind, String(e));
  } finally {
    setKind(dbLoaded, kind, true);
    setKind(dbLoadingKind, kind, false);
  }
}

/** Lädt beide Engines parallel. */
export async function loadDatabases() {
  await Promise.all(DB_KINDS.map(loadEngine));
}

/** Lädt beim ersten Besuch (mit Ladezustand), sonst leiser Refresh. */
export async function ensureDatabases() {
  if (DB_KINDS.every((k) => get(dbLoaded)[k])) {
    loadDatabases();
  } else {
    await loadDatabases();
  }
}

/**
 * Legt eine Datenbank an.
 * @param {DbKind} kind
 * @param {string} name
 */
export async function createDatabase(kind, name) {
  await invoke("cmd_db_create", { kind, name });
  await loadEngine(kind);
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
    toast.success(`Datenbank „${name}“ gelöscht.`);
  } catch (e) {
    console.error("Datenbank löschen fehlgeschlagen:", e);
    toast.error(errorText("Datenbank konnte nicht gelöscht werden", e));
  }
  await loadEngine(kind);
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

/**
 * Verbindungs-URL für eine Datenbank (lokale Entwicklung, Admin-Zugang).
 * @param {DbKind} kind
 * @param {string} database
 * @param {number} port Host-Port des Dienstes.
 */
export function connectionUrl(kind, database, port) {
  return /** @type {string} */ (connectionString(kind, port, database));
}

/**
 * Zufälliges Passwort (nur Buchstaben/Ziffern, damit es in jeder
 * Verbindungs-URL und Shell ohne Escaping funktioniert).
 * @param {number} [length]
 */
export function generatePassword(length = 20) {
  const chars =
    "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
  // Rejection Sampling, damit keine Verteilungsschieflage entsteht.
  const limit = 256 - (256 % chars.length);
  let out = "";
  while (out.length < length) {
    const bytes = crypto.getRandomValues(new Uint8Array(length));
    for (const b of bytes) {
      if (b < limit && out.length < length) out += chars[b % chars.length];
    }
  }
  return out;
}
