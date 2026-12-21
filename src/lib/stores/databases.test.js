/**
 * Tests für die reinen Hilfsfunktionen aus stores/databases.js.
 *
 *   bun test src/lib/stores/databases.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { connectionUrl, generatePassword } from "./databases.js";

test("Verbindungs-URL für MariaDB", () => {
  assert.equal(
    connectionUrl("mariadb", "meine_app", 8306),
    "mysql://root:root@127.0.0.1:8306/meine_app",
  );
});

test("Verbindungs-URL für PostgreSQL", () => {
  assert.equal(
    connectionUrl("postgres", "meine_app", 8432),
    "postgresql://postgres:postgres@127.0.0.1:8432/meine_app",
  );
});

test("Passwort hat die gewünschte Länge und nur URL-sichere Zeichen", () => {
  for (const length of [8, 20, 64]) {
    const pw = generatePassword(length);
    assert.equal(pw.length, length);
    assert.match(pw, /^[A-Za-z0-9]+$/);
  }
});

test("Passwörter sind (praktisch sicher) verschieden", () => {
  assert.notEqual(generatePassword(), generatePassword());
});
