/**
 * Tests für die reine Listen-Logik aus stores/terminals.js.
 *
 *   bun test src/lib/stores/terminals.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addSession,
  removeSession,
  clampDockHeight,
  startupInput,
} from "./terminals.js";

/** @param {string} id @param {string} [title] */
const s = (id, title = id) => ({ id, title, cwd: "" });

test("addSession wählt die neue Sitzung aus", () => {
  const r = addSession([s("a")], s("b"));
  assert.deepEqual(r.sessions.map((x) => x.id), ["a", "b"]);
  assert.equal(r.activeId, "b");
});

test("addSession nummeriert doppelte Titel", () => {
  let r = addSession([], s("1", "shop"));
  r = addSession(r.sessions, s("2", "shop"));
  r = addSession(r.sessions, s("3", "shop"));
  assert.deepEqual(r.sessions.map((x) => x.title), ["shop", "shop 2", "shop 3"]);
});

test("removeSession lässt die aktive Auswahl unberührt, wenn eine andere geht", () => {
  const r = removeSession([s("a"), s("b"), s("c")], "a", "b");
  assert.deepEqual(r.sessions.map((x) => x.id), ["a", "c"]);
  assert.equal(r.activeId, "a");
});

test("removeSession wählt nach dem Schließen den Nachbarn", () => {
  assert.equal(removeSession([s("a"), s("b"), s("c")], "b", "b").activeId, "c");
  assert.equal(removeSession([s("a"), s("b"), s("c")], "c", "c").activeId, "b");
});

test("removeSession der letzten Sitzung lässt keine Auswahl zurück", () => {
  const r = removeSession([s("a")], "a", "a");
  assert.deepEqual(r.sessions, []);
  assert.equal(r.activeId, null);
});

test("removeSession ignoriert unbekannte IDs", () => {
  const list = [s("a")];
  const r = removeSession(list, "a", "zzz");
  assert.equal(r.sessions, list);
  assert.equal(r.activeId, "a");
});

test("clampDockHeight bleibt im sinnvollen Bereich", () => {
  assert.equal(clampDockHeight(50, 1000), 120);
  assert.equal(clampDockHeight(5000, 1000), 800);
  assert.equal(clampDockHeight(300, 1000), 300);
  assert.equal(clampDockHeight(300, 100), 160);
});

test("startupInput hängt Enter an und kürzt Leerraum", () => {
  assert.equal(startupInput("mkcert -install"), "mkcert -install\r");
  assert.equal(startupInput("  mkcert -install \n"), "mkcert -install\r");
});

test("startupInput sendet nichts ohne Befehl", () => {
  for (const value of [undefined, null, "", "   "]) {
    assert.equal(startupInput(value), "", String(value));
  }
});

test("startupInput lehnt mehrzeilige Befehle ab", () => {
  assert.equal(startupInput("echo a\nrm -rf x"), "");
  assert.equal(startupInput("echo a\rb"), "");
});

test("startupInput lehnt Steuerzeichen und Nicht-ASCII ab", () => {
  for (const value of ["ls\x03", "a\x1b[2J", "a\x04", "a\x15b", "a\tb", "ä"]) {
    assert.equal(startupInput(value), "", JSON.stringify(value));
  }
});

test("addSession behält den Startbefehl", () => {
  const r = addSession([], { ...s("a"), command: "mkcert -install" });
  assert.equal(r.sessions[0].command, "mkcert -install");
});
