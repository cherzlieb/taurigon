/**
 * Terminal-Sitzungen (Dock am unteren Rand, siehe TerminalDock.svelte).
 *
 * Die Sitzungsliste lebt im Frontend; das Backend kennt nur die
 * Session-IDs. Die Listen-Logik steht in reinen Funktionen (testbar).
 */
import { writable, get } from "svelte/store";

/**
 * @typedef {object} TerminalSession
 * @property {string} id Session-ID (auch im Backend verwendet).
 * @property {string} title Anzeigename im Tab.
 * @property {string} cwd Startverzeichnis ("" = Home).
 */

/**
 * Hängt eine Sitzung an und wählt sie aus. Doppelte Titel werden
 * nummeriert („shop“, „shop 2“ …).
 * @param {TerminalSession[]} sessions
 * @param {TerminalSession} session
 * @returns {{ sessions: TerminalSession[]; activeId: string }}
 */
export function addSession(sessions, session) {
  const taken = new Set(sessions.map((s) => s.title));
  let title = session.title;
  for (let n = 2; taken.has(title); n++) title = `${session.title} ${n}`;
  return {
    sessions: [...sessions, { ...session, title }],
    activeId: session.id,
  };
}

/**
 * Entfernt eine Sitzung. War sie aktiv, rückt der Nachbar (sonst der
 * Vorgänger) nach.
 * @param {TerminalSession[]} sessions
 * @param {string | null} activeId
 * @param {string} id
 * @returns {{ sessions: TerminalSession[]; activeId: string | null }}
 */
export function removeSession(sessions, activeId, id) {
  const index = sessions.findIndex((s) => s.id === id);
  if (index === -1) return { sessions, activeId };
  const rest = sessions.filter((s) => s.id !== id);
  if (activeId !== id) return { sessions: rest, activeId };
  const next = rest[index] ?? rest[index - 1] ?? null;
  return { sessions: rest, activeId: next ? next.id : null };
}

/**
 * Begrenzt die Dock-Höhe auf einen sinnvollen Bereich.
 * @param {number} height gewünschte Höhe in px
 * @param {number} viewport Fensterhöhe in px
 * @returns {number}
 */
export function clampDockHeight(height, viewport) {
  const max = Math.max(160, Math.floor(viewport * 0.8));
  return Math.min(max, Math.max(120, Math.round(height)));
}

/** @type {import("svelte/store").Writable<TerminalSession[]>} */
export const terminalSessions = writable([]);
/** @type {import("svelte/store").Writable<string | null>} */
export const activeTerminalId = writable(null);
/** Ist das Dock eingeklappt (nur Tab-Leiste sichtbar)? */
export const terminalCollapsed = writable(false);
/** Höhe des Docks in px (inkl. Tab-Leiste). */
export const terminalHeight = writable(320);

/**
 * Öffnet ein neues Terminal und klappt das Dock auf.
 * @param {string} title Anzeigename (z. B. Projektname).
 * @param {string} [cwd] Startverzeichnis; leer = Home.
 * @returns {string} Die neue Session-ID.
 */
export function openTerminal(title, cwd = "") {
  const id = crypto.randomUUID();
  const next = addSession(get(terminalSessions), { id, title, cwd });
  terminalSessions.set(next.sessions);
  activeTerminalId.set(next.activeId);
  terminalCollapsed.set(false);
  return id;
}

/**
 * Schließt ein Terminal (das Backend beendet die Shell beim Abbau der
 * Komponente).
 * @param {string} id
 */
export function closeTerminal(id) {
  const next = removeSession(get(terminalSessions), get(activeTerminalId), id);
  terminalSessions.set(next.sessions);
  activeTerminalId.set(next.activeId);
}
