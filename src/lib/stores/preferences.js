/**
 * Reine Hilfsfunktionen für die App-Einstellungen (ohne Tauri/Browser-APIs,
 * daher testbar). Die persistierten Stores selbst stehen in settings.js.
 */

/** Grenzen und Standard der Terminal-Schriftgröße (px). */
export const TERMINAL_FONT = { min: 10, max: 24, default: 13 };

/** Auswählbare Intervalle des Hintergrund-Refreshs in Sekunden (0 = aus). */
export const REFRESH_INTERVALS = [0, 15, 30, 60];

/** Auswahl für das Terminal-Farbschema. */
export const TERMINAL_THEMES = ["auto", "dark", "light"];

/** Projekttypen für neue Projekte. */
export const PROJECT_TYPES = ["php", "static"];

/**
 * Wandelt einen Wert in eine ganze Zahl innerhalb [min, max] um;
 * ungültige Eingaben ergeben `fallback`.
 * @param {unknown} value
 * @param {number} min
 * @param {number} max
 * @param {number} fallback
 * @returns {number}
 */
export function clampInt(value, min, max, fallback) {
  if (value === null || value === undefined || value === "") return fallback;
  const n = Math.round(Number(value));
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

/**
 * Liest einen Wahrheitswert aus gespeichertem Text.
 * @param {unknown} raw
 * @param {boolean} fallback
 * @returns {boolean}
 */
export function parseBool(raw, fallback) {
  if (raw === true || raw === "true") return true;
  if (raw === false || raw === "false") return false;
  return fallback;
}

/**
 * Liefert `raw`, wenn es in `allowed` vorkommt, sonst `fallback`.
 * @template T
 * @param {unknown} raw
 * @param {readonly T[]} allowed
 * @param {T} fallback
 * @returns {T}
 */
export function parseChoice(raw, allowed, fallback) {
  return /** @type {T | undefined} */ (allowed.find((a) => a === raw)) ?? fallback;
}

/**
 * Gültige Schriftgröße (px) aus gespeichertem Wert.
 * @param {unknown} raw
 * @returns {number}
 */
export function parseFontSize(raw) {
  return clampInt(raw, TERMINAL_FONT.min, TERMINAL_FONT.max, TERMINAL_FONT.default);
}

/**
 * Gültiges Refresh-Intervall (Sekunden) aus gespeichertem Wert.
 * @param {unknown} raw
 * @returns {number}
 */
export function parseRefreshInterval(raw) {
  const n = Number(raw);
  return REFRESH_INTERVALS.includes(n) ? n : 0;
}

/**
 * Welches Farbschema nutzt das Terminal tatsächlich?
 * @param {string} setting "auto" | "dark" | "light"
 * @param {"light" | "dark"} appTheme Das aktuelle App-Theme.
 * @returns {"light" | "dark"}
 */
export function resolveTerminalTheme(setting, appTheme) {
  if (setting === "dark" || setting === "light") return setting;
  return appTheme === "light" ? "light" : "dark";
}

/** xterm-Farbschemata. */
const PALETTES = {
  dark: {
    background: "#0a0a0a",
    foreground: "#e5e5e5",
    cursor: "#e5e5e5",
    selectionBackground: "#3f3f46",
    scrollbarSliderBackground: "rgba(255, 255, 255, 0.2)",
    scrollbarSliderHoverBackground: "rgba(255, 255, 255, 0.35)",
    scrollbarSliderActiveBackground: "rgba(255, 255, 255, 0.5)",
  },
  light: {
    background: "#fafafa",
    foreground: "#1f2328",
    cursor: "#1f2328",
    selectionBackground: "#d0d7de",
    scrollbarSliderBackground: "rgba(0, 0, 0, 0.2)",
    scrollbarSliderHoverBackground: "rgba(0, 0, 0, 0.35)",
    scrollbarSliderActiveBackground: "rgba(0, 0, 0, 0.5)",
  },
};

/**
 * xterm-Farben für ein aufgelöstes Schema.
 * @param {"light" | "dark"} mode
 */
export function terminalPalette(mode) {
  return mode === "light" ? PALETTES.light : PALETTES.dark;
}

/**
 * IDs der Dienste, die beim Start automatisch gestartet werden: nur bereits
 * angelegte, aber gestoppte (nie neu erstellen – das würde Images laden).
 * @param {{ id: string }[]} services
 * @param {Record<string, { state?: string } | undefined>} statuses
 * @returns {string[]}
 */
export function autostartServiceIds(services, statuses) {
  return services
    .filter((s) => statuses[s.id]?.state === "stopped")
    .map((s) => s.id);
}

// ---- Fenster ---------------------------------------------------------------

/** Fenstermodi beim Start: normal, maximiert (mit Rahmen) oder Vollbild. */
export const WINDOW_MODES = ["windowed", "maximized", "fullscreen"];

/** Titelleiste: die des Systems oder eine eigene mit Fenster-Schaltflächen. */
export const TITLEBARS = ["system", "custom"];

/** Grenzen und Standard der Fenstergröße (logische px). */
export const WINDOW_SIZE = {
  minWidth: 1280,
  minHeight: 720,
  maxWidth: 7680,
  maxHeight: 4320,
  // Muss zur Startgröße in src-tauri/tauri.conf.json passen: dann ist beim
  // Start kein Fensteraufruf nötig.
  defaultWidth: 1920,
  defaultHeight: 1080,
};

/**
 * Gültige Fensterbreite aus gespeichertem Wert.
 * @param {unknown} raw
 * @returns {number}
 */
export function parseWindowWidth(raw) {
  return clampInt(
    raw,
    WINDOW_SIZE.minWidth,
    WINDOW_SIZE.maxWidth,
    WINDOW_SIZE.defaultWidth,
  );
}

/**
 * Gültige Fensterhöhe aus gespeichertem Wert.
 * @param {unknown} raw
 * @returns {number}
 */
export function parseWindowHeight(raw) {
  return clampInt(
    raw,
    WINDOW_SIZE.minHeight,
    WINDOW_SIZE.maxHeight,
    WINDOW_SIZE.defaultHeight,
  );
}

/** Gängige Fenstergrößen (logische px); „custom“ = freie Eingabe. */
export const WINDOW_PRESETS = [
  { id: "1280x720", width: 1280, height: 720, label: "1280 × 720 (HD)" },
  { id: "1280x800", width: 1280, height: 800, label: "1280 × 800 (WXGA)" },
  { id: "1440x900", width: 1440, height: 900, label: "1440 × 900 (WXGA+)" },
  { id: "1600x900", width: 1600, height: 900, label: "1600 × 900 (HD+)" },
  { id: "1920x1080", width: 1920, height: 1080, label: "1920 × 1080 (Full HD, Standard)" },
  { id: "2560x1440", width: 2560, height: 1440, label: "2560 × 1440 (WQHD)" },
];

/** Auswahl-ID für die freie Größe. */
export const CUSTOM_SIZE = "custom";

/** Standard-Vorgabe der Fenstergröße. */
export const DEFAULT_WINDOW_PRESET = "1920x1080";

/**
 * Gültige Größen-Vorgabe (bekannte ID oder „custom“), sonst der Standard.
 * @param {unknown} raw
 * @returns {string}
 */
export function parseWindowPreset(raw) {
  return (
    [...WINDOW_PRESETS.map((p) => p.id), CUSTOM_SIZE].find((id) => id === raw) ??
    DEFAULT_WINDOW_PRESET
  );
}

/**
 * Tatsächliche Fenstergröße zur Auswahl: bei einer Vorgabe deren Maße, bei
 * „custom“ die eingegebenen Werte.
 * @param {string} preset
 * @param {number} customWidth
 * @param {number} customHeight
 * @returns {{ width: number; height: number }}
 */
export function resolveWindowSize(preset, customWidth, customHeight) {
  const found = WINDOW_PRESETS.find((p) => p.id === preset);
  return found
    ? { width: found.width, height: found.height }
    : { width: customWidth, height: customHeight };
}

// ---- Skalierung ------------------------------------------------------------

/** Skalierung der gesamten Oberfläche in ganzen Prozent: 100–250. */
export const UI_SCALE = { min: 100, max: 250, default: 100 };

/** Schnellwahl der Skalierung; „Eigene“ erlaubt die freie Eingabe. */
export const UI_SCALE_PRESETS = [
  { id: "small", label: "Klein", value: 100 },
  { id: "medium", label: "Mittel", value: 125 },
  { id: "large", label: "Groß", value: 150 },
];

/** Auswahl-ID für eine freie Skalierung über den Regler. */
export const CUSTOM_SCALE = "custom";

/**
 * Gültige Skalierung aus gespeichertem Wert: auf ganze Prozent gerundet und
 * auf 100–250 begrenzt (ältere Werte wie 50/75 → 100); ungültig → 100.
 * @param {unknown} raw
 * @returns {number}
 */
export function parseUiScale(raw) {
  return clampInt(raw, UI_SCALE.min, UI_SCALE.max, UI_SCALE.default);
}

/**
 * @typedef {{ ok: true, value: number } | { ok: false, error: string }} UiScaleInputResult
 */

/**
 * Prüft eine Eingabe im Feld „Eigene“ (Text oder Zahl aus einem Zahlenfeld).
 * Anders als `parseUiScale` wird nicht geklemmt: Ungültiges wird gemeldet
 * und nicht gespeichert.
 * @param {unknown} raw
 * @returns {UiScaleInputResult}
 */
export function parseUiScaleInput(raw) {
  const text = raw === null || raw === undefined ? "" : String(raw).trim();
  if (!/^\d+$/.test(text)) {
    return { ok: false, error: "Bitte eine ganze Zahl eingeben." };
  }
  const value = Number(text);
  if (value < UI_SCALE.min || value > UI_SCALE.max) {
    return {
      ok: false,
      error: `Die Skalierung muss zwischen ${UI_SCALE.min} und ${UI_SCALE.max} % liegen.`,
    };
  }
  return { ok: true, value };
}

/**
 * Schnellwahl-ID zu einer Skalierung: die passende Vorgabe oder „custom“.
 * @param {number} percent
 * @returns {string}
 */
export function uiScalePreset(percent) {
  return UI_SCALE_PRESETS.find((p) => p.value === percent)?.id ?? CUSTOM_SCALE;
}
