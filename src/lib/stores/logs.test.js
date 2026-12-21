/**
 * Tests für stores/logs.js.
 *
 *   bun test src/lib/stores/logs.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  parseLogLines,
  mergeLogs,
  filterEntries,
  formatTime,
  timeKey,
  entriesToText,
} from "./logs.js";

test("Zeilen mit Zeitstempel werden zerlegt", () => {
  const entries = parseLogLines(
    "proxy",
    "2026-12-21T13:57:30.123456789+01:00 GET / 200\n2026-12-21T13:57:31+01:00 \n",
  );
  assert.deepEqual(entries, [
    { source: "proxy", ts: "2026-12-21T13:57:30.123456789+01:00", text: "GET / 200" },
    { source: "proxy", ts: "2026-12-21T13:57:31+01:00", text: "" },
  ]);
});

test("Fortsetzungszeilen übernehmen den vorigen Zeitstempel", () => {
  const entries = parseLogLines(
    "mariadb",
    "2026-12-21T10:00:00Z start\n  eingerückte Zeile\n\nnoch eine\n",
  );
  assert.equal(entries.length, 3);
  assert.equal(entries[1].ts, "2026-12-21T10:00:00Z");
  assert.equal(entries[1].text, "  eingerückte Zeile");
  assert.equal(entries[2].text, "noch eine");
});

test("leere Ausgabe ergibt keine Einträge", () => {
  assert.deepEqual(parseLogLines("x", ""), []);
});

test("Zeitschlüssel kommt mit Nanosekunden und Zeitzone zurecht", () => {
  const a = timeKey("2026-12-21T13:57:30.123456789+01:00");
  const b = timeKey("2026-12-21T12:57:30.124Z");
  assert.ok(a > 0 && b > 0);
  // Gleiche Uhrzeit in verschiedenen Zeitzonen, 1 ms Unterschied.
  assert.equal(b - a, 1);
  assert.equal(timeKey("kein Datum"), 0);
});

test("mehrere Quellen werden zeitlich zusammengeführt", () => {
  const merged = mergeLogs([
    { id: "a", text: "2026-12-21T10:00:01Z a1\n2026-12-21T10:00:03Z a2\n" },
    { id: "b", text: "2026-12-21T10:00:02Z b1\n2026-12-21T10:00:04Z b2\n" },
  ]);
  assert.deepEqual(
    merged.map((e) => `${e.source}:${e.text}`),
    ["a:a1", "b:b1", "a:a2", "b:b2"],
  );
});

test("bei gleichem Zeitstempel bleibt die Reihenfolge stabil", () => {
  const merged = mergeLogs([
    { id: "a", text: "2026-12-21T10:00:00Z a1\n2026-12-21T10:00:00Z a2\n" },
    { id: "b", text: "2026-12-21T10:00:00Z b1\n" },
  ]);
  assert.deepEqual(
    merged.map((e) => e.text),
    ["a1", "a2", "b1"],
  );
});

test("Filter ignoriert Groß-/Kleinschreibung, leer liefert alles", () => {
  const entries = parseLogLines("x", "2026-12-21T10:00:00Z Error: boom\n2026-12-21T10:00:01Z ok\n");
  assert.equal(filterEntries(entries, "").length, 2);
  assert.deepEqual(
    filterEntries(entries, "ERROR").map((e) => e.text),
    ["Error: boom"],
  );
  assert.equal(filterEntries(entries, "nichts").length, 0);
});

test("Uhrzeit wird aus dem Zeitstempel gelesen", () => {
  assert.equal(formatTime("2026-12-21T13:57:30.1+01:00"), "13:57:30");
  assert.equal(formatTime(""), "");
});

test("Kopiertext enthält Uhrzeit, Quelle und Zeile", () => {
  const entries = parseLogLines("proxy", "2026-12-21T13:57:30Z hallo\n");
  assert.equal(entriesToText(entries, { proxy: "Nginx-Proxy" }), "13:57:30 [Nginx-Proxy] hallo");
});
