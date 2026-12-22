/**
 * Tests für die reinen Hilfsfunktionen aus stores/projects.js.
 *
 *   bun test src/lib/stores/projects.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { filterProjects, isProjectOnline } from "./projects.js";

/** @param {string} name */
const project = (name) => ({
  id: 1,
  name,
  domain: `${name}.localhost`,
  project_type: "php",
  php_version: "8.3",
  path: `/tmp/${name}`,
  created_at: "",
});

const list = [project("shop"), project("blog-neu"), project("api")];

test("leerer Suchtext liefert alle Projekte", () => {
  assert.equal(filterProjects(list, ""), list);
  assert.equal(filterProjects(list, "   "), list);
});

test("Suche nach Namen, ohne Beachtung der Groß-/Kleinschreibung", () => {
  assert.deepEqual(
    filterProjects(list, "SHO").map((p) => p.name),
    ["shop"],
  );
});

test("Suche findet auch in der Domain", () => {
  assert.equal(filterProjects(list, "localhost").length, 3);
  assert.deepEqual(
    filterProjects(list, "neu.local").map((p) => p.name),
    ["blog-neu"],
  );
});

test("ohne Treffer ist die Liste leer", () => {
  assert.deepEqual(filterProjects(list, "xyz"), []);
});

test("online: Webserver läuft, bei PHP auch der eigene Container", () => {
  const shop = project("shop");
  const site = { ...project("site"), project_type: "static" };
  const components = [
    { id: "php-shop", state: "running" },
    { id: "php-blog-neu", state: "stopped" },
  ];
  assert.equal(isProjectOnline(shop, true, components), true);
  assert.equal(isProjectOnline(site, true, []), true);
  assert.equal(isProjectOnline(project("blog-neu"), true, components), false);
  assert.equal(isProjectOnline(project("api"), true, components), false);
  assert.equal(isProjectOnline(shop, false, components), false);
  assert.equal(isProjectOnline(site, false, components), false);
});
