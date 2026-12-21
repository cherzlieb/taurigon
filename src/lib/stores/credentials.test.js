/**
 * Tests für stores/credentials.js.
 *
 *   bun test src/lib/stores/credentials.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { serviceCredentials, connectionString } from "./credentials.js";

test("bekannte Dienste haben Zugangsdaten, unbekannte nicht", () => {
  assert.equal(serviceCredentials("mariadb")?.user, "root");
  assert.equal(serviceCredentials("postgres")?.password, "postgres");
  assert.equal(serviceCredentials("redis")?.user, "");
  assert.equal(serviceCredentials("nope"), null);
});

test("Verbindungs-URLs je Dienst", () => {
  assert.equal(connectionString("mariadb", 8306), "mysql://root:root@127.0.0.1:8306");
  assert.equal(
    connectionString("postgres", 8432, "app"),
    "postgresql://postgres:postgres@127.0.0.1:8432/app",
  );
  assert.equal(connectionString("redis", 8379), "redis://127.0.0.1:8379");
  assert.equal(connectionString("nope", 1), null);
});

test("Datenbankname wird URL-kodiert", () => {
  assert.equal(
    connectionString("mariadb", 1, "a b"),
    "mysql://root:root@127.0.0.1:1/a%20b",
  );
});
