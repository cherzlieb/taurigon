/**
 * App-Einstellungen (persistiert in localStorage).
 *
 * Reine Parse-/Prüf-Logik steht in preferences.js (testbar).
 */
import { writable } from "svelte/store";
import { browser } from "$app/env";
import {
  PROJECT_TYPES,
  TERMINAL_THEMES,
  TERMINAL_FONT,
  parseBool,
  parseChoice,
  parseFontSize,
  parseRefreshInterval,
  WINDOW_MODES,
  TITLEBARS,
  WINDOW_SIZE,
  parseWindowWidth,
  parseWindowHeight,
  parseWindowPreset,
  DEFAULT_WINDOW_PRESET,
  parseUiScale,
  UI_SCALE,
} from "./preferences.js";

/**
 * Erstellt einen Store, der automatisch in localStorage persistiert.
 * Gespeicherte Werte laufen durch `parse` (ungültige → Standardwert).
 * @template T
 * @param {string} key
 * @param {T} initial Standardwert.
 * @param {(raw: string | null) => T} parse Wandelt den gespeicherten Text um.
 * @returns {import("svelte/store").Writable<T> & { reset: () => void }}
 */
function persisted(key, initial, parse) {
  const start = browser ? parse(localStorage.getItem(key)) : initial;
  const store = writable(start);
  if (browser) {
    // Standardwerte werden nicht gespeichert: So gilt bei einer späteren
    // Änderung des Standards der neue, solange niemand etwas gewählt hat.
    store.subscribe((value) =>
      value === initial
        ? localStorage.removeItem(key)
        : localStorage.setItem(key, String(value)),
    );
  }
  return { ...store, reset: () => store.set(initial) };
}

/** @param {string} fallback */
const asString = (fallback) => (/** @type {string | null} */ raw) =>
  raw ?? fallback;

// ---- Editor ----------------------------------------------------------------

/**
 * Editor-Befehl zum Öffnen von Projekten.
 * Template mit optionalem `{path}`-Platzhalter. Default: VS Code.
 */
export const editorCommand = persisted(
  "editorCommand",
  "code {path}",
  asString("code {path}"),
);

// ---- Projekt-Standards -----------------------------------------------------

/** Vorausgewählter Typ im „Neues Projekt“-Formular. */
export const defaultProjectType = persisted(
  "defaultProjectType",
  "php",
  (raw) => parseChoice(raw, PROJECT_TYPES, "php"),
);

/** Vorausgewählte PHP-Version ("" = Standard des Backends). */
export const defaultPhpVersion = persisted(
  "defaultPhpVersion",
  "",
  asString(""),
);

// ---- Fenster ---------------------------------------------------------------

/** Fenstermodus beim Start: "windowed" | "maximized" | "fullscreen". */
export const windowMode = persisted("windowMode", "windowed", (raw) =>
  parseChoice(raw, WINDOW_MODES, "windowed"),
);

/** Größen-Vorgabe im Fenstermodus: ID aus WINDOW_PRESETS oder "custom". */
export const windowSizePreset = persisted(
  "windowSize",
  DEFAULT_WINDOW_PRESET,
  parseWindowPreset,
);

/** Skalierung der gesamten Oberfläche in Prozent (100–250, Schritt 25). */
export const uiScale = persisted("uiScale", UI_SCALE.default, parseUiScale);

/** Eigene Breite (nur bei Vorgabe "custom"), logische px. */
export const windowWidth = persisted(
  "windowCustomWidth",
  WINDOW_SIZE.defaultWidth,
  parseWindowWidth,
);

/** Eigene Höhe (nur bei Vorgabe "custom"), logische px. */
export const windowHeight = persisted(
  "windowCustomHeight",
  WINDOW_SIZE.defaultHeight,
  parseWindowHeight,
);

/** Titelleiste: "system" oder "custom" (eigene mit Minimieren/Maximieren/Schließen). */
export const titlebar = persisted("titlebar", "system", (raw) =>
  parseChoice(raw, TITLEBARS, "system"),
);

// ---- Terminal --------------------------------------------------------------

/** Shell fürs Terminal ("" = Standard des Systems). */
export const terminalShell = persisted("terminalShell", "", asString(""));

/** Schriftgröße im Terminal in px. */
export const terminalFontSize = persisted(
  "terminalFontSize",
  TERMINAL_FONT.default,
  parseFontSize,
);

/** Farbschema des Terminals: "auto" folgt dem App-Theme. */
export const terminalTheme = persisted("terminalTheme", "auto", (raw) =>
  parseChoice(raw, TERMINAL_THEMES, "auto"),
);

// ---- Verhalten -------------------------------------------------------------

/** Angelegte, gestoppte Dienste beim App-Start automatisch starten. */
export const autostartServices = persisted(
  "autostartServices",
  false,
  (raw) => parseBool(raw, false),
);

/** Webserver (Nginx + PHP-FPM) beim App-Start automatisch starten. */
export const autostartWeb = persisted("autostartWeb", false, (raw) =>
  parseBool(raw, false),
);

/** Intervall des Status-Refreshs im Hintergrund in Sekunden (0 = aus). */
export const refreshInterval = persisted(
  "refreshInterval",
  0,
  parseRefreshInterval,
);

/** Setzt alle Einstellungen außer dem Erscheinungsbild zurück. */
export function resetPreferences() {
  for (const store of [
    editorCommand,
    defaultProjectType,
    defaultPhpVersion,
    windowMode,
    windowSizePreset,
    uiScale,
    windowWidth,
    windowHeight,
    titlebar,
    terminalShell,
    terminalFontSize,
    terminalTheme,
    autostartServices,
    autostartWeb,
    refreshInterval,
  ]) {
    store.reset();
  }
}
