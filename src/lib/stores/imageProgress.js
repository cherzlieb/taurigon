/**
 * Fortschritt beim Image-Download und -Build (Tauri-Event `image-progress`).
 *
 * Die Komponente `ImageProgress.svelte` ist einmal global im Layout
 * eingebunden. Fehlermeldungen zeigt nicht diese Anzeige, sondern der
 * jeweilige Aufruf (Toast bzw. Dialog).
 */
import { writable } from "svelte/store";
import { listen } from "@tauri-apps/api/event";

/** @typedef {"pull" | "build"} ProgressPhase */

/**
 * Nutzdaten des Events.
 * @typedef {object} ProgressEvent
 * @property {string} image
 * @property {ProgressPhase} phase
 * @property {"running" | "done" | "error"} state
 * @property {string} line Ausgabezeile (darf leer sein).
 * @property {number | null} step
 * @property {number | null} total
 */

/**
 * Ein laufender Vorgang.
 * @typedef {object} ImageTask
 * @property {string} key Eindeutig je Phase und Image.
 * @property {string} image
 * @property {ProgressPhase} phase
 * @property {string} line Letzte nicht leere Ausgabezeile.
 * @property {number | null} step
 * @property {number | null} total
 */

/**
 * Verarbeitet ein Event: `running` legt den Vorgang an bzw. aktualisiert ihn,
 * `done` und `error` entfernen ihn. Fehlt in einem Folge-Event die Zeile oder
 * der Schritt, bleibt der letzte bekannte Wert stehen.
 * @param {ImageTask[]} tasks
 * @param {ProgressEvent} event
 * @returns {ImageTask[]}
 */
export function applyProgress(tasks, event) {
  const key = `${event.phase}:${event.image}`;
  if (event.state !== "running") return tasks.filter((t) => t.key !== key);

  const old = tasks.find((t) => t.key === key);
  const hasSteps = event.step != null && event.total != null && event.total > 0;
  /** @type {ImageTask} */
  const task = {
    key,
    image: event.image,
    phase: event.phase,
    line: event.line.trim() || (old?.line ?? ""),
    step: hasSteps ? event.step : (old?.step ?? null),
    total: hasSteps ? event.total : (old?.total ?? null),
  };
  return old ? tasks.map((t) => (t.key === key ? task : t)) : [...tasks, task];
}

/**
 * Laufende Vorgänge in der Reihenfolge ihres Beginns.
 * @type {import("svelte/store").Writable<ImageTask[]>}
 */
export const imageTasks = writable([]);

/**
 * Abonniert das Backend-Event.
 * @returns {() => void} Stopp-Funktion.
 */
export function startImageProgress() {
  let stopped = false;
  /** @type {(() => void) | undefined} */
  let unlisten;
  listen(
    "image-progress",
    /** @param {import("@tauri-apps/api/event").Event<ProgressEvent>} event */
    (event) => imageTasks.update((tasks) => applyProgress(tasks, event.payload)),
  )
    .then((off) => {
      if (stopped) off();
      else unlisten = off;
    })
    .catch((e) => console.error("Fortschritts-Anzeige nicht verfügbar:", e));
  return () => {
    stopped = true;
    unlisten?.();
    imageTasks.set([]);
  };
}
