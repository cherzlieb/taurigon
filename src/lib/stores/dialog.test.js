/**
 * Tests für die Promise-API von stores/dialog.js.
 *
 * Bewusst ohne Test-Framework (nur Node-Bordmittel, keine Abhängigkeit):
 *   node --test src/lib/stores/dialog.test.js
 */
import { test, beforeEach } from "node:test";
import assert from "node:assert/strict";
import { get } from "svelte/store";
import { activeDialog, confirmDialog, closeDialog } from "./dialog.js";

/** Prüft, ob eine Promise (noch) offen ist. */
async function isPending(promise) {
  const marker = Symbol("pending");
  const winner = await Promise.race([promise, Promise.resolve(marker)]);
  return winner === marker;
}

beforeEach(() => {
  // Evtl. offenen Dialog aus einem vorherigen Test schließen.
  closeDialog(null);
});

test("ohne offenen Dialog ist activeDialog null", () => {
  assert.equal(get(activeDialog), null);
});

test("confirmDialog setzt activeDialog mit allen Request-Feldern", async () => {
  const request = {
    title: "Löschen?",
    message: "Text",
    confirmLabel: "Löschen",
    danger: true,
    option: { label: "Daten auch löschen" },
  };
  const p = confirmDialog(request);
  const current = get(activeDialog);
  assert.ok(current);
  assert.equal(current.title, "Löschen?");
  assert.equal(current.message, "Text");
  assert.equal(current.confirmLabel, "Löschen");
  assert.equal(current.danger, true);
  assert.deepEqual(current.option, { label: "Daten auch löschen" });
  assert.equal(typeof current.resolve, "function");
  assert.ok(await isPending(p));
  closeDialog(null);
  await p;
});

test("Bestätigen liefert das Ergebnis und schließt den Dialog", async () => {
  const p = confirmDialog({ title: "A" });
  closeDialog({ option: false });
  assert.deepEqual(await p, { option: false });
  assert.equal(get(activeDialog), null);
});

test("Bestätigen mit angehakter Option liefert option: true", async () => {
  const p = confirmDialog({ title: "A", option: { label: "x" } });
  closeDialog({ option: true });
  assert.deepEqual(await p, { option: true });
});

test("Abbruch liefert null und schließt den Dialog", async () => {
  const p = confirmDialog({ title: "A" });
  closeDialog(null);
  assert.equal(await p, null);
  assert.equal(get(activeDialog), null);
});

test("zweiter Dialog bricht den ersten mit null ab", async () => {
  const first = confirmDialog({ title: "Erster" });
  const second = confirmDialog({ title: "Zweiter" });

  assert.equal(await first, null);
  assert.equal(get(activeDialog)?.title, "Zweiter");
  assert.ok(await isPending(second));

  closeDialog({ option: true });
  assert.deepEqual(await second, { option: true });
  assert.equal(get(activeDialog), null);
});

test("doppeltes closeDialog (Doppelklick) ist ein No-op", async () => {
  const p = confirmDialog({ title: "A" });
  closeDialog({ option: false });
  // Zweiter Aufruf darf nicht werfen und nichts verändern.
  assert.doesNotThrow(() => closeDialog(null));
  assert.deepEqual(await p, { option: false });
  assert.equal(get(activeDialog), null);
});

test("closeDialog ohne offenen Dialog wirft nicht", () => {
  assert.doesNotThrow(() => closeDialog({ option: true }));
  assert.equal(get(activeDialog), null);
});
