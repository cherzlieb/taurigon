/**
 * Farbschema des Terminals als Store – gilt auch für die Log-Ansichten, damit
 * Terminal und Logs gleich aussehen. „auto“ folgt dem App-Theme.
 */
import { derived } from "svelte/store";
import { theme } from "./theme.js";
import { terminalTheme } from "./settings.js";
import { resolveTerminalTheme, terminalPalette } from "./preferences.js";

/** Aufgelöstes Schema: "light" | "dark". */
export const terminalMode = derived(
  [terminalTheme, theme],
  ([$terminalTheme, $theme]) => resolveTerminalTheme($terminalTheme, $theme),
);

/** xterm-/Log-Farben zum aktuellen Schema. */
export const terminalColors = derived(terminalMode, ($mode) =>
  terminalPalette($mode),
);
