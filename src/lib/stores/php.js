/**
 * PHP-Versions-Hilfsfunktionen (rein, ohne Tauri-Aufrufe – daher testbar).
 *
 * Die Liste der Versionen liefert das Backend (`cmd_php_versions`), siehe
 * `phpVersions` in stores/projects.js.
 */

/**
 * @typedef {object} PhpVersion
 * @property {string} version z. B. `8.5`
 * @property {boolean} is_default Vorauswahl für neue Projekte.
 * @property {boolean} deprecated Veraltet (bleibt nutzbar).
 * @property {string} eol_date Ende des Security-Supports, ISO `yyyy-mm-dd`.
 */

/**
 * Prüft, ob ein Text ein gültiges ISO-Datum (`yyyy-mm-dd`) ist.
 * @param {unknown} iso
 * @returns {iso is string}
 */
export function isIsoDate(iso) {
  if (typeof iso !== "string") return false;
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return false;
  const [year, month, day] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const d = new Date(Date.UTC(year, month - 1, day));
  return (
    d.getUTCFullYear() === year &&
    d.getUTCMonth() === month - 1 &&
    d.getUTCDate() === day
  );
}

/**
 * Formatiert ein ISO-Datum deutsch (`31.12.2026`). Ungültige Eingaben
 * ergeben einen leeren Text.
 * @param {unknown} iso
 * @returns {string}
 */
export function formatDateDe(iso) {
  if (!isIsoDate(iso)) return "";
  const [year, month, day] = iso.split("-");
  return `${day}.${month}.${year}`;
}

/**
 * Wandelt ein Datum in den lokalen Kalendertag als ISO-Text um.
 * @param {Date} date
 * @returns {string}
 */
export function toIsoDay(date) {
  const pad = (/** @type {number} */ n) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/**
 * Ist der Stichtag vorbei (liegt heute danach)? `eol_date` ist der letzte
 * Tag mit Sicherheitsupdates – am Tag selbst gilt er also noch nicht als
 * vorbei. Ungültige Daten gelten als nicht vorbei.
 * @param {unknown} iso
 * @param {Date} [today]
 * @returns {boolean}
 */
export function isDatePassed(iso, today = new Date()) {
  if (!isIsoDate(iso)) return false;
  // ISO-Texte gleicher Länge lassen sich direkt vergleichen.
  return iso < toIsoDay(today);
}

/**
 * Anzeigetext einer Version für die Auswahl.
 * @param {PhpVersion} v
 * @returns {string}
 */
export function phpVersionLabel(v) {
  if (v.is_default) return `PHP ${v.version} (Standard)`;
  if (v.deprecated) return `PHP ${v.version} – veraltet`;
  return `PHP ${v.version}`;
}

/**
 * Optionen für `Select.svelte`.
 * @param {PhpVersion[]} versions
 * @returns {{ value: string, label: string }[]}
 */
export function phpVersionOptions(versions) {
  return versions.map((v) => ({ value: v.version, label: phpVersionLabel(v) }));
}

/**
 * Sucht eine Version in der Liste.
 * @param {PhpVersion[]} versions
 * @param {string | null | undefined} version
 * @returns {PhpVersion | undefined}
 */
export function findPhpVersion(versions, version) {
  if (!version) return undefined;
  return versions.find((v) => v.version === version);
}

/**
 * Standardversion für neue Projekte; ohne Markierung die neueste (erste).
 * @param {PhpVersion[]} versions
 * @returns {string | null}
 */
export function defaultPhpVersion(versions) {
  const v = versions.find((x) => x.is_default) ?? versions[0];
  return v ? v.version : null;
}

/**
 * Hinweistext für eine veraltete Version, sonst `null`.
 * @param {PhpVersion | undefined} v
 * @param {Date} [today]
 * @returns {string | null}
 */
export function deprecationNotice(v, today = new Date()) {
  if (!v || !v.deprecated) return null;
  const date = formatDateDe(v.eol_date);
  if (!date) return `PHP ${v.version} ist veraltet.`;
  return isDatePassed(v.eol_date, today)
    ? `Die Sicherheitsupdates für PHP ${v.version} endeten am ${date}.`
    : `PHP ${v.version} erhält nur noch bis zum ${date} Sicherheitsupdates.`;
}

/**
 * Status-Badge für die PHP-Version eines bestehenden Projekts, sonst `null`.
 *
 * - Version nicht mehr in der Liste → „nicht unterstützt“ (das Backend
 *   schreibt dafür keinen vHost, die Website wird nicht ausgeliefert).
 * - Version veraltet → „veraltet“.
 * Solange die Liste nicht geladen ist (leer), wird nichts angezeigt.
 * @param {PhpVersion[]} versions
 * @param {string | null | undefined} version
 * @param {Date} [today]
 * @returns {{ kind: "unsupported" | "deprecated", label: string, notice: string } | null}
 */
export function projectPhpStatus(versions, version, today = new Date()) {
  if (versions.length === 0 || !version) return null;
  const v = findPhpVersion(versions, version);
  if (!v) {
    return {
      kind: "unsupported",
      label: "nicht unterstützt",
      notice:
        `PHP ${version} wird nicht mehr unterstützt. Die Website wird nicht ` +
        "ausgeliefert, bis das Projekt eine unterstützte Version nutzt.",
    };
  }
  const notice = deprecationNotice(v, today);
  return notice ? { kind: "deprecated", label: "veraltet", notice } : null;
}
