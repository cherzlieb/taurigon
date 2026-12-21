/**
 * Tests für die Port-Validierung in stores/port.js.
 *
 * Bewusst ohne Test-Framework (nur Node-Bordmittel, keine Abhängigkeit):
 *   node --test src/lib/stores/port.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  parsePort,
  portErrorText,
  PORT_MIN,
  PORT_MAX,
  PORT_ERROR_FALLBACK,
} from "./port.js";

test("gültige Ports als Zahl und als Text", () => {
  assert.deepEqual(parsePort(8080), { ok: true, port: 8080 });
  assert.deepEqual(parsePort("3307"), { ok: true, port: 3307 });
  assert.deepEqual(parsePort("  6380 "), { ok: true, port: 6380 });
});

test("Grenzen sind eingeschlossen", () => {
  assert.deepEqual(parsePort(PORT_MIN), { ok: true, port: PORT_MIN });
  assert.deepEqual(parsePort(PORT_MAX), { ok: true, port: PORT_MAX });
});

test("Ports außerhalb des Bereichs werden abgelehnt", () => {
  for (const value of [0, 80, PORT_MIN - 1, PORT_MAX + 1, 99999]) {
    const r = parsePort(value);
    assert.equal(r.ok, false, `Port ${value}`);
    assert.match(/** @type {any} */ (r).error, /zwischen 1024 und 65535/);
  }
});

test("leere und nicht ganzzahlige Eingaben werden abgelehnt", () => {
  for (const value of [null, undefined, "", "   ", "abc", "80a", "8080.5", 8080.5, -8080, "-8080", NaN]) {
    const r = parsePort(value);
    assert.equal(r.ok, false, `Eingabe ${String(value)}`);
    assert.match(/** @type {any} */ (r).error, /ganze Zahl/);
  }
});

test("Backend-Fehler werden als Text übernommen", () => {
  assert.equal(portErrorText("Port 3306 ist belegt."), "Port 3306 ist belegt.");
  assert.equal(portErrorText("  Port belegt \n"), "Port belegt");
  assert.equal(portErrorText(new Error("kaputt")), "kaputt");
  assert.equal(portErrorText({ message: "aus Objekt" }), "aus Objekt");
  assert.equal(portErrorText(42), "42");
});

test("leere Backend-Fehler fallen auf einen Standardtext zurück", () => {
  for (const value of [null, undefined, "", "   ", new Error(""), { message: null }]) {
    assert.equal(portErrorText(value), PORT_ERROR_FALLBACK);
  }
});
