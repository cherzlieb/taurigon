/**
 * Tests für stores/toast.js.
 *
 * Bewusst ohne Test-Framework (nur Bordmittel):
 *   bun test src/lib/stores/toast.test.js
 */
import { test, beforeEach } from "node:test";
import assert from "node:assert/strict";
import { get } from "svelte/store";
import { toasts, toast, dismissToast, errorText } from "./toast.js";

beforeEach(() => {
  for (const t of get(toasts)) dismissToast(t.id);
});

test("ohne Meldung ist die Liste leer", () => {
  assert.deepEqual(get(toasts), []);
});

test("toast.error fügt eine Meldung mit Art und Text hinzu", () => {
  const id = toast.error("kaputt");
  const list = get(toasts);
  assert.equal(list.length, 1);
  assert.equal(list[0].id, id);
  assert.equal(list[0].kind, "error");
  assert.equal(list[0].message, "kaputt");
});

test("dismissToast entfernt nur die angegebene Meldung", () => {
  const a = toast.success("a");
  const b = toast.info("b");
  dismissToast(a);
  const list = get(toasts);
  assert.equal(list.length, 1);
  assert.equal(list[0].id, b);
});

test("es bleiben höchstens vier Meldungen sichtbar (älteste fallen raus)", () => {
  for (let i = 1; i <= 6; i++) toast.info(`m${i}`);
  const list = get(toasts);
  assert.equal(list.length, 4);
  assert.deepEqual(
    list.map((t) => t.message),
    ["m3", "m4", "m5", "m6"],
  );
});

test("errorText hängt die Ursache an den Kontext", () => {
  assert.equal(errorText("Start fehlgeschlagen", "Port belegt"), "Start fehlgeschlagen: Port belegt");
});
