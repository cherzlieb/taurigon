/**
 * Fenster-Steuerung (Modus, Größe, Titelleiste) über die Tauri-Window-API.
 *
 * Fehler (z. B. im Browser ohne Tauri) werden nur geloggt – das Fenster
 * bleibt dann einfach unverändert.
 *
 * Jede `apply…`-Funktion tut nichts, wenn der gewünschte Zustand schon
 * gilt. Der Start-Zustand entspricht `src-tauri/tauri.conf.json`
 * (normales Fenster, System-Titelleiste, 100 %): Mit den Standard-
 * Einstellungen entstehen beim App-Start so keine Fensteraufrufe, die das
 * Fenster zum Neuaufbau/Neuzeichnen zwingen würden.
 */
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { toast } from "./toast.js";
import { WINDOW_SIZE, UI_SCALE } from "./preferences.js";

/** Zuletzt angewendeter Zustand (Start = Konfiguration des Fensters). */
const applied = {
  mode: "windowed",
  width: WINDOW_SIZE.defaultWidth,
  height: WINDOW_SIZE.defaultHeight,
  titlebar: "system",
  scale: UI_SCALE.default,
};

/**
 * Führt eine Fensteraktion aus und meldet Fehler nur im Log.
 * @param {string} what
 * @param {(win: import("@tauri-apps/api/window").Window) => Promise<unknown>} action
 * @returns {Promise<boolean>} `true`, wenn die Aktion gelungen ist.
 */
async function run(what, action) {
  try {
    await action(getCurrentWindow());
    return true;
  } catch (e) {
    console.error(`${what} fehlgeschlagen:`, e);
    return false;
  }
}

/**
 * Wendet Modus und (im Fenstermodus) die Größe an.
 * @param {"windowed" | "maximized" | "fullscreen"} mode
 * @param {number} width
 * @param {number} height
 */
export async function applyWindowMode(mode, width, height) {
  // Größe zählt nur im Fenstermodus.
  const sameSize = mode !== "windowed" || (applied.width === width && applied.height === height);
  if (applied.mode === mode && sameSize) return;

  const ok = await run("Fenstermodus", async (win) => {
    if (mode === "fullscreen") {
      await win.setFullscreen(true);
      return;
    }
    await win.setFullscreen(false);
    if (mode === "maximized") {
      await win.maximize();
      return;
    }
    await win.unmaximize();
    await win.setSize(new LogicalSize(width, height));
    await win.center();
  });
  if (ok) {
    applied.mode = mode;
    if (mode === "windowed") {
      applied.width = width;
      applied.height = height;
    }
  }
}

/**
 * Skaliert die gesamte Oberfläche (Webview-Zoom).
 * @param {number} percent 100–250
 */
export async function applyUiScale(percent) {
  if (applied.scale === percent) return;
  try {
    await getCurrentWebview().setZoom(percent / 100);
    applied.scale = percent;
  } catch (e) {
    console.error("Skalierung fehlgeschlagen:", e);
  }
}

/**
 * Schaltet die Titelleiste des Systems ein oder aus.
 * @param {"system" | "custom"} bar
 */
export async function applyTitlebar(bar) {
  if (applied.titlebar === bar) return;
  if (await run("Titelleiste", (win) => win.setDecorations(bar === "system"))) {
    applied.titlebar = bar;
  }
}

export const minimizeWindow = () => run("Minimieren", (w) => w.minimize());
export const toggleMaximizeWindow = () =>
  run("Maximieren", (w) => w.toggleMaximize());
export const closeWindow = () => run("Schließen", (w) => w.close());

/** Vollbild vorübergehend umschalten (F11), ohne die Einstellung zu ändern. */
export const toggleFullscreen = () => {
  // Zustand unbekannt: die nächste Moduswahl wird sicher angewendet.
  applied.mode = "unknown";
  return run("Vollbild", async (w) =>
    w.setFullscreen(!(await w.isFullscreen())),
  );
};

/**
 * Aktuelle Fenstergröße in logischen px (für „Aktuelle Größe übernehmen“).
 * @returns {Promise<{ width: number; height: number } | null>}
 */
export async function currentWindowSize() {
  try {
    const win = getCurrentWindow();
    const [size, scale] = await Promise.all([win.innerSize(), win.scaleFactor()]);
    return {
      width: Math.round(size.width / scale),
      height: Math.round(size.height / scale),
    };
  } catch (e) {
    console.error("Fenstergröße lesen fehlgeschlagen:", e);
    toast.error("Die aktuelle Fenstergröße konnte nicht gelesen werden.");
    return null;
  }
}

/**
 * Ruft `callback` auf, wenn sich Größe/Zustand des Fensters ändern, und
 * einmal sofort. `callback` bekommt, ob das Fenster maximiert ist.
 * @param {(maximized: boolean) => void} callback
 * @returns {Promise<() => void>} Abmelde-Funktion.
 */
export async function watchMaximized(callback) {
  try {
    const win = getCurrentWindow();
    callback(await win.isMaximized());
    return await win.onResized(async () => callback(await win.isMaximized()));
  } catch (e) {
    console.error("Fenster beobachten fehlgeschlagen:", e);
    return () => {};
  }
}
