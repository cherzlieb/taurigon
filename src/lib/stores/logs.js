/**
 * Hilfsfunktionen für die Log-Ansicht: Zeilen parsen, mehrere Container
 * zeitlich zusammenführen und filtern. Rein funktional (ohne Backend-Zugriff),
 * damit sie sich ohne Tauri testen lassen.
 */

/**
 * Eine Log-Zeile eines Containers.
 * @typedef {object} LogEntry
 * @property {string} source Kennung der Quelle (z. B. `mariadb`, `proxy`).
 * @property {string} ts Zeitstempel wie von Podman/Docker geliefert (ISO 8601).
 * @property {string} text Zeileninhalt ohne Zeitstempel.
 */

/** Zeile beginnt mit einem ISO-Zeitstempel (`podman logs --timestamps`). */
const TS_LINE = /^(\d{4}-\d{2}-\d{2}T\S+)(?: (.*))?$/;

/**
 * Zerlegt die Ausgabe von `logs --timestamps` in Einträge. Zeilen ohne
 * Zeitstempel (Fortsetzungszeilen) übernehmen den der vorigen Zeile.
 * @param {string} source
 * @param {string} text
 * @returns {LogEntry[]}
 */
export function parseLogLines(source, text) {
  /** @type {LogEntry[]} */
  const entries = [];
  let lastTs = "";
  for (const line of text.split("\n")) {
    if (line === "") continue;
    const m = TS_LINE.exec(line);
    if (m) {
      lastTs = m[1];
      entries.push({ source, ts: m[1], text: m[2] ?? "" });
    } else {
      entries.push({ source, ts: lastTs, text: line });
    }
  }
  return entries;
}

/**
 * Sortierschlüssel (Millisekunden) eines Zeitstempels. Nachkommastellen
 * jenseits der Millisekunden werden abgeschnitten, weil nicht jede
 * JavaScript-Engine mehr als drei Stellen parst. Unlesbare Zeitstempel → 0.
 * @param {string} ts
 * @returns {number}
 */
export function timeKey(ts) {
  const ms = Date.parse(ts.replace(/(\.\d{3})\d+/, "$1"));
  return Number.isNaN(ms) ? 0 : ms;
}

/**
 * Führt die Einträge mehrerer Quellen zeitlich zusammen (älteste zuerst).
 * Bei gleichem Zeitstempel bleibt die Reihenfolge der Quellen und der Zeilen
 * erhalten.
 * @param {{ id: string; text: string }[]} sources
 * @returns {LogEntry[]}
 */
export function mergeLogs(sources) {
  const keyed = sources.flatMap((s, si) =>
    parseLogLines(s.id, s.text).map((entry, li) => ({
      entry,
      key: timeKey(entry.ts),
      si,
      li,
    })),
  );
  keyed.sort((a, b) => a.key - b.key || a.si - b.si || a.li - b.li);
  return keyed.map((k) => k.entry);
}

/**
 * Filtert Einträge nach Suchtext (Groß-/Kleinschreibung egal). Leer = alle.
 * @param {LogEntry[]} entries
 * @param {string} query
 * @returns {LogEntry[]}
 */
export function filterEntries(entries, query) {
  const q = query.trim().toLowerCase();
  if (!q) return entries;
  return entries.filter((e) => e.text.toLowerCase().includes(q));
}

/**
 * Uhrzeit (`HH:MM:SS`) aus einem ISO-Zeitstempel; leer, wenn keiner da ist.
 * @param {string} ts
 * @returns {string}
 */
export function formatTime(ts) {
  const m = /T(\d{2}:\d{2}:\d{2})/.exec(ts);
  return m ? m[1] : "";
}

/**
 * Text für „Alles kopieren“: eine Zeile je Eintrag mit Uhrzeit und Quelle.
 * @param {LogEntry[]} entries
 * @param {Record<string, string>} labels Anzeigenamen je Quell-Kennung.
 * @returns {string}
 */
export function entriesToText(entries, labels) {
  return entries
    .map((e) => `${formatTime(e.ts)} [${labels[e.source] ?? e.source}] ${e.text}`)
    .join("\n");
}
