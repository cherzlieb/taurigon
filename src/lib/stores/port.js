/**
 * Port-Hilfsfunktionen (rein, ohne Tauri-Aufrufe – daher testbar).
 *
 * Die Validierung hier ist nur eine grobe Vorprüfung im Frontend. Ob der
 * Port tatsächlich frei ist, prüft das Backend beim Speichern.
 */

/** Kleinster erlaubter Port (darunter sind privilegierte Ports). */
export const PORT_MIN = 1024;
/** Größter gültiger Port. */
export const PORT_MAX = 65535;

/**
 * @typedef {{ ok: true, port: number } | { ok: false, error: string }} PortResult
 */

/**
 * Prüft eine Port-Eingabe (Text oder Zahl aus einem Zahlenfeld).
 * @param {unknown} raw
 * @returns {PortResult}
 */
export function parsePort(raw) {
  const text = raw === null || raw === undefined ? "" : String(raw).trim();
  if (!/^\d+$/.test(text)) {
    return { ok: false, error: "Bitte eine ganze Zahl eingeben." };
  }
  const port = Number(text);
  if (port < PORT_MIN || port > PORT_MAX) {
    return {
      ok: false,
      error: `Der Port muss zwischen ${PORT_MIN} und ${PORT_MAX} liegen.`,
    };
  }
  return { ok: true, port };
}

/** Ersatztext, falls das Backend keine verwertbare Meldung liefert. */
export const PORT_ERROR_FALLBACK = "Der Port konnte nicht geändert werden.";

/**
 * Macht aus einem Backend-Fehler (meist ein String, selten ein Error-Objekt)
 * einen anzeigbaren Text.
 * @param {unknown} e
 * @returns {string}
 */
export function portErrorText(e) {
  let text = "";
  if (typeof e === "string") {
    text = e;
  } else if (e instanceof Error) {
    text = e.message;
  } else if (e && typeof e === "object" && "message" in e) {
    text = String(/** @type {{ message: unknown }} */ (e).message ?? "");
  } else if (e !== null && e !== undefined) {
    text = String(e);
  }
  text = text.trim();
  return text || PORT_ERROR_FALLBACK;
}
