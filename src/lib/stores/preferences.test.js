/**
 * Tests für stores/preferences.js.
 *
 *   bun test src/lib/stores/preferences.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  clampInt,
  parseBool,
  parseChoice,
  parseFontSize,
  parseRefreshInterval,
  resolveTerminalTheme,
  terminalPalette,
  autostartServiceIds,
  TERMINAL_FONT,
} from "./preferences.js";

test("clampInt begrenzt und rundet", () => {
  assert.equal(clampInt("15", 10, 24, 13), 15);
  assert.equal(clampInt(3, 10, 24, 13), 10);
  assert.equal(clampInt(99, 10, 24, 13), 24);
  assert.equal(clampInt(12.6, 10, 24, 13), 13);
});

test("clampInt nutzt den Fallback bei ungültigen Werten", () => {
  for (const bad of [null, undefined, "", "abc", NaN, Infinity]) {
    assert.equal(clampInt(bad, 10, 24, 13), 13);
  }
});

test("parseBool versteht gespeicherten Text", () => {
  assert.equal(parseBool("true", false), true);
  assert.equal(parseBool("false", true), false);
  assert.equal(parseBool(null, true), true);
  assert.equal(parseBool("ja", false), false);
});

test("parseChoice akzeptiert nur erlaubte Werte", () => {
  assert.equal(parseChoice("dark", ["auto", "dark"], "auto"), "dark");
  assert.equal(parseChoice("pink", ["auto", "dark"], "auto"), "auto");
  assert.equal(parseChoice(null, ["auto", "dark"], "auto"), "auto");
});

test("Schriftgröße bleibt im erlaubten Bereich", () => {
  assert.equal(parseFontSize("16"), 16);
  assert.equal(parseFontSize("2"), TERMINAL_FONT.min);
  assert.equal(parseFontSize("200"), TERMINAL_FONT.max);
  assert.equal(parseFontSize("x"), TERMINAL_FONT.default);
});

test("Refresh-Intervall nur aus der Auswahl, sonst aus", () => {
  assert.equal(parseRefreshInterval("30"), 30);
  assert.equal(parseRefreshInterval(0), 0);
  assert.equal(parseRefreshInterval("7"), 0);
  assert.equal(parseRefreshInterval(null), 0);
});

test("Terminal-Schema folgt bei „auto“ dem App-Theme", () => {
  assert.equal(resolveTerminalTheme("auto", "light"), "light");
  assert.equal(resolveTerminalTheme("auto", "dark"), "dark");
  assert.equal(resolveTerminalTheme("dark", "light"), "dark");
  assert.equal(resolveTerminalTheme("light", "dark"), "light");
  assert.equal(resolveTerminalTheme("unsinn", "light"), "light");
});

test("Paletten unterscheiden sich im Hintergrund", () => {
  assert.notEqual(
    terminalPalette("dark").background,
    terminalPalette("light").background,
  );
});

test("Autostart nimmt nur gestoppte, bereits angelegte Dienste", () => {
  const services = [{ id: "a" }, { id: "b" }, { id: "c" }, { id: "d" }];
  const statuses = {
    a: { state: "stopped" },
    b: { state: "running" },
    c: { state: "not_found" },
  };
  assert.deepEqual(autostartServiceIds(services, statuses), ["a"]);
});

import {
  parseWindowWidth,
  parseWindowHeight,
  WINDOW_SIZE,
  WINDOW_MODES,
  TITLEBARS,
} from "./preferences.js";

test("Fenstergröße bleibt im erlaubten Bereich", () => {
  assert.equal(parseWindowWidth("1400"), 1400);
  assert.equal(parseWindowWidth("100"), WINDOW_SIZE.minWidth);
  assert.equal(parseWindowWidth("99999"), WINDOW_SIZE.maxWidth);
  assert.equal(parseWindowWidth(null), WINDOW_SIZE.defaultWidth);
  assert.equal(parseWindowHeight("800"), 800);
  assert.equal(parseWindowHeight("10"), WINDOW_SIZE.minHeight);
  assert.equal(parseWindowHeight("x"), WINDOW_SIZE.defaultHeight);
});

test("Fenstermodi und Titelleisten sind festgelegt", () => {
  assert.deepEqual(WINDOW_MODES, ["windowed", "maximized", "fullscreen"]);
  assert.deepEqual(TITLEBARS, ["system", "custom"]);
  assert.equal(parseChoice("fullscreen", WINDOW_MODES, "windowed"), "fullscreen");
  assert.equal(parseChoice("kiosk", WINDOW_MODES, "windowed"), "windowed");
});

import {
  WINDOW_PRESETS,
  parseWindowPreset,
  resolveWindowSize,
  parseUiScale,
  UI_SCALE,
  UI_SCALE_PRESETS,
  CUSTOM_SCALE,
  uiScalePreset,
  parseUiScaleInput,
} from "./preferences.js";

test("Fenstergrößen-Vorgaben haben eindeutige IDs und gültige Maße", () => {
  const ids = WINDOW_PRESETS.map((p) => p.id);
  assert.equal(new Set(ids).size, ids.length);
  for (const p of WINDOW_PRESETS) {
    assert.equal(p.id, `${p.width}x${p.height}`);
    assert.equal(parseWindowWidth(p.width), p.width);
    assert.equal(parseWindowHeight(p.height), p.height);
  }
});

test("parseWindowPreset kennt Vorgaben und „custom“", () => {
  assert.equal(parseWindowPreset("1920x1080"), "1920x1080");
  assert.equal(parseWindowPreset("custom"), "custom");
  assert.equal(parseWindowPreset("640x480"), "1920x1080");
  assert.equal(parseWindowPreset(null), "1920x1080");
});

test("resolveWindowSize nutzt bei Vorgaben deren Maße, bei custom die Eingabe", () => {
  assert.deepEqual(resolveWindowSize("1280x720", 999, 999), {
    width: 1280,
    height: 720,
  });
  assert.deepEqual(resolveWindowSize("custom", 1111, 777), {
    width: 1111,
    height: 777,
  });
});

test("Skalierung: ganze Prozent zwischen 100 und 250", () => {
  assert.equal(UI_SCALE.min, 100);
  assert.equal(UI_SCALE.max, 250);
  assert.equal("step" in UI_SCALE, false);
  assert.equal(parseUiScale("150"), 150);
  assert.equal(parseUiScale(137), 137);
  assert.equal(parseUiScale(137.6), 138);
  assert.equal(parseUiScale(137.4), 137);
  assert.equal(parseUiScale(10), UI_SCALE.min);
  assert.equal(parseUiScale(900), UI_SCALE.max);
  assert.equal(parseUiScale("x"), 100);
  assert.equal(parseUiScale(null), 100);
});

test("Skalierung: Schnellwahl-Werte sind gültig", () => {
  assert.deepEqual(
    UI_SCALE_PRESETS.map((p) => p.value),
    [100, 125, 150],
  );
  for (const p of UI_SCALE_PRESETS) {
    assert.equal(parseUiScale(p.value), p.value);
    assert.equal(parseUiScale(String(p.value)), p.value);
  }
});

test("Skalierung: Wert → Schnellwahl", () => {
  assert.equal(uiScalePreset(100), "small");
  assert.equal(uiScalePreset(125), "medium");
  assert.equal(uiScalePreset(150), "large");
  assert.equal(uiScalePreset(175), CUSTOM_SCALE);
  assert.equal(uiScalePreset(250), CUSTOM_SCALE);
  assert.equal(uiScalePreset(parseUiScale("75")), "small");
});

test("Skalierung: gespeicherte Werte älterer Versionen", () => {
  // Früher erlaubt, jetzt unter dem Minimum → 100.
  assert.equal(parseUiScale("50"), 100);
  assert.equal(parseUiScale("75"), 100);
  for (let v = UI_SCALE.min; v <= UI_SCALE.max; v += 25) {
    assert.equal(parseUiScale(String(v)), v);
  }
});

test("Skalierung: Randwerte", () => {
  assert.equal(parseUiScale(99), 100);
  assert.equal(parseUiScale(99.6), 100);
  assert.equal(parseUiScale(100), 100);
  assert.equal(parseUiScale(0), 100);
  assert.equal(parseUiScale(-50), 100);
  assert.equal(parseUiScale(250), 250);
  assert.equal(parseUiScale(250.4), 250);
  assert.equal(parseUiScale(251), 250);
  assert.equal(parseUiScale(""), 100);
  assert.equal(parseUiScale(undefined), 100);
});

test("Skalierung: Eingabe „Eigene“ – gültige Werte", () => {
  assert.deepEqual(parseUiScaleInput("137"), { ok: true, value: 137 });
  assert.deepEqual(parseUiScaleInput(" 100 "), { ok: true, value: 100 });
  assert.deepEqual(parseUiScaleInput(250), { ok: true, value: 250 });
});

test("Skalierung: Eingabe „Eigene“ – ungültige Werte werden gemeldet, nicht geklemmt", () => {
  for (const raw of ["", null, undefined, "abc", "137.6", "-120", "1e2"]) {
    const r = parseUiScaleInput(raw);
    assert.equal(r.ok, false, String(raw));
    if (!r.ok) assert.match(r.error, /ganze Zahl/);
  }
  for (const raw of [99, "251", 0, 1000]) {
    const r = parseUiScaleInput(raw);
    assert.equal(r.ok, false, String(raw));
    if (!r.ok) assert.match(r.error, /zwischen 100 und 250/);
  }
});
