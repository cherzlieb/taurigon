/**
 * Zugangsdaten der Datendienste (lokale Entwicklung).
 *
 * Spiegelt die festen Werte aus dem Backend-Katalog
 * (`src-tauri/src/services/catalog.rs`): MariaDB-Root-Passwort „root“,
 * PostgreSQL-Passwort „postgres“, Redis ohne Anmeldung. Die Ports sind nur an
 * 127.0.0.1 gebunden, die Werte also nur lokal nutzbar.
 */

/** Host, unter dem die Dienste vom Rechner aus erreichbar sind. */
export const SERVICE_HOST = "127.0.0.1";

/**
 * @typedef {object} ServiceCredentials
 * @property {string} scheme URL-Schema (z. B. `mysql`).
 * @property {string} user Benutzer (leer = keine Anmeldung).
 * @property {string} password Passwort (leer = keine Anmeldung).
 */

/** @type {Record<string, ServiceCredentials>} */
const CREDENTIALS = {
  mariadb: { scheme: "mysql", user: "root", password: "root" },
  postgres: { scheme: "postgresql", user: "postgres", password: "postgres" },
  redis: { scheme: "redis", user: "", password: "" },
};

/**
 * Zugangsdaten eines Dienstes (`null` bei unbekanntem Dienst).
 * @param {string} id Dienst-Kennung, z. B. `mariadb`.
 * @returns {ServiceCredentials | null}
 */
export function serviceCredentials(id) {
  return CREDENTIALS[id] ?? null;
}

/**
 * Verbindungs-URL eines Dienstes, optional mit Datenbankname.
 * @param {string} id Dienst-Kennung.
 * @param {number} port Host-Port des Dienstes.
 * @param {string} [database] Datenbankname (entfällt bei Redis).
 * @returns {string | null} `null` bei unbekanntem Dienst.
 */
export function connectionString(id, port, database = "") {
  const c = serviceCredentials(id);
  if (!c) return null;
  const auth = c.user ? `${c.user}:${c.password}@` : "";
  const path = database ? `/${encodeURIComponent(database)}` : "";
  return `${c.scheme}://${auth}${SERVICE_HOST}:${port}${path}`;
}
