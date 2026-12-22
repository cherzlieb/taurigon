/**
 * Tests für stores/imageProgress.js.
 *
 *   bun test src/lib/stores/imageProgress.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { get } from "svelte/store";
import { applyProgress, imageTasks, startImageProgress } from "./imageProgress.js";

/** @param {Partial<import("./imageProgress.js").ProgressEvent>} [patch] */
const event = (patch = {}) => ({
  image: "docker.io/library/nginx",
  phase: /** @type {const} */ ("pull"),
  state: /** @type {const} */ ("running"),
  line: "",
  step: null,
  total: null,
  ...patch,
});

test("running legt einen Vorgang an und aktualisiert ihn", () => {
  let tasks = applyProgress([], event({ line: "eins" }));
  tasks = applyProgress(tasks, event({ line: "zwei" }));
  assert.equal(tasks.length, 1);
  assert.equal(tasks[0].line, "zwei");
  assert.equal(tasks[0].step, null);
});

test("leere Zeile und fehlender Schritt behalten den letzten Wert", () => {
  let tasks = applyProgress([], event({ line: "STEP 2/5", step: 2, total: 5 }));
  tasks = applyProgress(tasks, event({ line: "  " }));
  assert.equal(tasks[0].line, "STEP 2/5");
  assert.equal(tasks[0].step, 2);
  assert.equal(tasks[0].total, 5);
});

test("Vorgänge je Image und Phase bleiben getrennt und in Reihenfolge", () => {
  let tasks = applyProgress([], event({ image: "a" }));
  tasks = applyProgress(tasks, event({ image: "a", phase: "build" }));
  tasks = applyProgress(tasks, event({ image: "b" }));
  tasks = applyProgress(tasks, event({ image: "a", line: "neu" }));
  assert.deepEqual(
    tasks.map((t) => t.key),
    ["pull:a", "build:a", "pull:b"],
  );
});

test("done und error entfernen nur den betroffenen Vorgang", () => {
  let tasks = applyProgress([], event({ image: "a" }));
  tasks = applyProgress(tasks, event({ image: "b" }));
  tasks = applyProgress(tasks, event({ image: "a", state: "done" }));
  assert.deepEqual(
    tasks.map((t) => t.image),
    ["b"],
  );
  tasks = applyProgress(tasks, event({ image: "b", state: "error", line: "kaputt" }));
  assert.deepEqual(tasks, []);
});

test("Ende ohne bekannten Vorgang (Listener kam zu spät) ändert nichts", () => {
  assert.deepEqual(applyProgress([], event({ state: "done" })), []);
  assert.deepEqual(applyProgress([], event({ state: "error" })), []);
});

test("derselbe Vorgang beginnt nach done wieder ohne alte Werte", () => {
  let tasks = applyProgress([], event({ line: "alt", step: 5, total: 5 }));
  tasks = applyProgress(tasks, event({ state: "done" }));
  tasks = applyProgress(tasks, event());
  assert.equal(tasks[0].line, "");
  assert.equal(tasks[0].step, null);
});

test("total 0 gilt nicht als Schrittangabe", () => {
  const tasks = applyProgress([], event({ step: 0, total: 0 }));
  assert.equal(tasks[0].step, null);
  assert.equal(tasks[0].total, null);
});

/**
 * Minimaler Ersatz für die Tauri-Brücke, die `listen` im Webview nutzt.
 * @param {(ctx: { emit: (payload: object) => void, calls: string[] }) => Promise<void>} run
 */
async function withTauri(run) {
  /** @type {string[]} */
  const calls = [];
  /** @type {(e: object) => void} */
  let handler = () => {};
  const g = /** @type {any} */ (globalThis);
  const before = g.window;
  g.window = {
    __TAURI_INTERNALS__: {
      transformCallback: (/** @type {(e: object) => void} */ cb) => {
        handler = cb;
        return 1;
      },
      invoke: async (/** @type {string} */ cmd) => {
        calls.push(cmd);
        return 7;
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
  };
  try {
    await run({ emit: (payload) => handler({ payload }), calls });
  } finally {
    g.window = before;
  }
}

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

test("startImageProgress füllt den Store und leert ihn beim Stoppen", async () => {
  await withTauri(async ({ emit, calls }) => {
    const stop = startImageProgress();
    await tick();
    emit(event({ line: "läuft" }));
    assert.equal(get(imageTasks).length, 1);
    stop();
    await tick();
    assert.deepEqual(get(imageTasks), []);
    assert.deepEqual(calls, ["plugin:event|listen", "plugin:event|unlisten"]);
  });
});

test("Stoppen vor Abschluss der Registrierung meldet den Listener ab", async () => {
  await withTauri(async ({ calls }) => {
    startImageProgress()();
    await tick();
    assert.deepEqual(calls, ["plugin:event|listen", "plugin:event|unlisten"]);
  });
});
