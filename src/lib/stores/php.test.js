/**
 * Tests für die PHP-Versions-Hilfen in stores/php.js.
 *
 * Bewusst ohne Test-Framework (nur Node-Bordmittel, keine Abhängigkeit):
 *   node --test src/lib/stores/php.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isIsoDate,
  formatDateDe,
  toIsoDay,
  isDatePassed,
  phpVersionLabel,
  phpVersionOptions,
  findPhpVersion,
  defaultPhpVersion,
  deprecationNotice,
  projectPhpStatus,
} from "./php.js";

/** @type {import("./php.js").PhpVersion[]} */
const VERSIONS = [
  { version: "8.6", is_default: true, deprecated: false, eol_date: "2030-12-31" },
  { version: "8.5", is_default: false, deprecated: false, eol_date: "2029-12-31" },
  { version: "8.4", is_default: false, deprecated: false, eol_date: "2028-12-31" },
  { version: "8.3", is_default: false, deprecated: false, eol_date: "2027-12-31" },
  { version: "8.2", is_default: false, deprecated: true, eol_date: "2026-12-31" },
];

/** Lokaler Kalendertag (Monat 1-basiert). */
const day = (/** @type {number} */ y, /** @type {number} */ m, /** @type {number} */ d) =>
  new Date(y, m - 1, d, 12, 0, 0);

test("ISO-Daten werden erkannt", () => {
  assert.equal(isIsoDate("2026-12-31"), true);
  assert.equal(isIsoDate("2028-02-29"), true);
  for (const value of ["", "2026-13-01", "2026-02-30", "2027-02-29", "31.12.2026", "2026-1-1", null, undefined, 20261231]) {
    assert.equal(isIsoDate(value), false, `Eingabe ${String(value)}`);
  }
});

test("Datum wird deutsch formatiert", () => {
  assert.equal(formatDateDe("2026-12-31"), "31.12.2026");
  assert.equal(formatDateDe("2027-01-05"), "05.01.2027");
  assert.equal(formatDateDe("kaputt"), "");
  assert.equal(formatDateDe(undefined), "");
});

test("lokaler Kalendertag als ISO-Text", () => {
  assert.equal(toIsoDay(day(2026, 3, 7)), "2026-03-07");
  assert.equal(toIsoDay(new Date(2026, 11, 31, 23, 59)), "2026-12-31");
});

test("Stichtag: vorher, am Tag selbst und danach", () => {
  assert.equal(isDatePassed("2026-12-31", day(2026, 12, 21)), false);
  // eol_date ist der letzte Tag mit Updates → am Tag selbst noch nicht vorbei.
  assert.equal(isDatePassed("2026-12-31", day(2026, 12, 31)), false);
  assert.equal(isDatePassed("2026-12-31", day(2027, 1, 1)), true);
  assert.equal(isDatePassed("ungültig", day(2030, 1, 1)), false);
});

test("Labels für Standard, veraltet und normal", () => {
  assert.equal(phpVersionLabel(VERSIONS[0]), "PHP 8.6 (Standard)");
  assert.equal(phpVersionLabel(VERSIONS[4]), "PHP 8.2 – veraltet");
  assert.equal(phpVersionLabel(VERSIONS[1]), "PHP 8.5");
});

test("Optionen behalten die Reihenfolge des Backends", () => {
  const options = phpVersionOptions(VERSIONS);
  assert.deepEqual(
    options.map((o) => o.value),
    ["8.6", "8.5", "8.4", "8.3", "8.2"],
  );
  assert.deepEqual(options[0], { value: "8.6", label: "PHP 8.6 (Standard)" });
  assert.deepEqual(phpVersionOptions([]), []);
});

test("Version suchen", () => {
  assert.equal(findPhpVersion(VERSIONS, "8.2"), VERSIONS[4]);
  assert.equal(findPhpVersion(VERSIONS, "7.4"), undefined);
  assert.equal(findPhpVersion(VERSIONS, null), undefined);
  assert.equal(findPhpVersion(VERSIONS, ""), undefined);
});

test("Standardversion: markierte, sonst neueste, sonst keine", () => {
  assert.equal(defaultPhpVersion(VERSIONS), "8.6");
  const unmarked = VERSIONS.map((v) => ({ ...v, is_default: false }));
  assert.equal(defaultPhpVersion(unmarked), "8.6");
  assert.equal(defaultPhpVersion([]), null);
});

test("Hinweis nur für veraltete Versionen", () => {
  assert.equal(deprecationNotice(VERSIONS[1], day(2026, 12, 21)), null);
  assert.equal(deprecationNotice(undefined, day(2026, 12, 21)), null);
});

test("Hinweis vor und nach dem Support-Ende", () => {
  assert.equal(
    deprecationNotice(VERSIONS[4], day(2026, 12, 21)),
    "PHP 8.2 erhält nur noch bis zum 31.12.2026 Sicherheitsupdates.",
  );
  assert.equal(
    deprecationNotice(VERSIONS[4], day(2026, 12, 31)),
    "PHP 8.2 erhält nur noch bis zum 31.12.2026 Sicherheitsupdates.",
  );
  assert.equal(
    deprecationNotice(VERSIONS[4], day(2027, 1, 1)),
    "Die Sicherheitsupdates für PHP 8.2 endeten am 31.12.2026.",
  );
});

test("Projekt-Status: nicht unterstützt, veraltet, ok", () => {
  const today = day(2026, 12, 21);
  const unsupported = projectPhpStatus(VERSIONS, "7.4", today);
  assert.equal(unsupported?.kind, "unsupported");
  assert.equal(unsupported?.label, "nicht unterstützt");
  assert.match(unsupported?.notice ?? "", /PHP 7\.4 wird nicht mehr unterstützt/);

  const deprecated = projectPhpStatus(VERSIONS, "8.2", today);
  assert.equal(deprecated?.kind, "deprecated");
  assert.equal(deprecated?.label, "veraltet");

  assert.equal(projectPhpStatus(VERSIONS, "8.5", today), null);
  // Liste noch nicht geladen oder keine Version → kein Badge.
  assert.equal(projectPhpStatus([], "7.4", today), null);
  assert.equal(projectPhpStatus(VERSIONS, null, today), null);
});

test("Hinweis ohne verwertbares Datum", () => {
  const v = { ...VERSIONS[4], eol_date: "" };
  assert.equal(deprecationNotice(v, day(2026, 12, 21)), "PHP 8.2 ist veraltet.");
});
