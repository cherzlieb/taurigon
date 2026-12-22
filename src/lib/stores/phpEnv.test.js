/**
 * Tests für die reinen Hilfsfunktionen aus stores/phpEnv.js.
 *
 *   bun test src/lib/stores/phpEnv.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { componentTitle, hasCustomPhpEnv } from "./phpEnv.js";

test("Titel: PHP-Container mit Projekt und Version, sonst der Name", () => {
  assert.equal(
    componentTitle({ id: "php-shop-neu", name: "PHP · shop-neu", php_version: "8.6" }),
    "shop-neu · PHP 8.6",
  );
  assert.equal(
    componentTitle({ id: "proxy", name: "Nginx-Proxy", php_version: null }),
    "Nginx-Proxy",
  );
});

test("eigene Umgebung: Tools oder Containerfile-Zeilen", () => {
  assert.equal(hasCustomPhpEnv({}), false);
  assert.equal(hasCustomPhpEnv({ tools: [], containerfile_extra: " \n" }), false);
  assert.equal(hasCustomPhpEnv({ tools: ["node"] }), true);
  assert.equal(hasCustomPhpEnv({ containerfile_extra: "RUN true" }), true);
});
