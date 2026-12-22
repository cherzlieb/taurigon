/**
 * Tests für die reinen Hilfsfunktionen aus stores/ssl.js.
 *
 *   bun test src/lib/stores/ssl.test.js
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  sslState,
  httpsBlockedReason,
  projectUrl,
  replaceProject,
  SSL_STATE_LABELS,
  NSS_TOOL_COMMANDS,
  httpsTrustHint,
  DEFAULT_HTTPS_PORT,
  windowsCaView,
  WINDOWS_CA_LABELS,
} from "./ssl.js";
import { startupInput } from "./terminals.js";

/** @param {Partial<import("./ssl.js").SslStatus>} over */
const status = (over = {}) => ({
  ca_root: "/home/u/.local/share/taurigon/ca",
  system_trusted: true,
  nss_trusted: null,
  ...over,
});

test("sslState: ohne Status unbekannt", () => {
  assert.equal(sslState(null), "unknown");
  assert.equal(sslState(undefined), "unknown");
});

test("sslState: ohne CA (Fehler) unbekannt", () => {
  assert.equal(sslState(status({ ca_root: null, ca_error: "defekt" })), "unknown");
});

test("sslState: System- oder NSS-Eintrag genügt unter Linux", () => {
  assert.equal(sslState(status()), "ready");
  assert.equal(sslState(status({ system_trusted: false, nss_trusted: true })), "ready");
  assert.equal(sslState(status({ system_trusted: false, nss_trusted: false })), "untrusted");
  assert.equal(sslState(status({ system_trusted: null })), "untrusted");
});

test("sslState: unter WSL zählt nur der Windows-Speicher", () => {
  assert.equal(sslState(status({ is_wsl: true, windows_ca_installed: false })), "untrusted");
  assert.equal(sslState(status({ is_wsl: true, windows_ca_installed: null })), "untrusted");
  assert.equal(
    sslState(status({ is_wsl: true, system_trusted: false, windows_ca_installed: true })),
    "ready",
  );
});

test("HTTPS ist nur bei unbekanntem Status gesperrt, untrusted gibt einen Hinweis", () => {
  for (const state of /** @type {const} */ (["unknown", "untrusted", "ready"])) {
    assert.ok(SSL_STATE_LABELS[state], state);
  }
  assert.match(String(httpsBlockedReason("unknown")), /Einstellungen/);
  assert.equal(httpsBlockedReason("untrusted"), null);
  assert.equal(httpsBlockedReason("ready"), null);
  assert.match(String(httpsTrustHint("untrusted")), /Einstellungen/);
  assert.equal(httpsTrustHint("ready"), null);
});

test("projectUrl: HTTPS mit Port", () => {
  assert.equal(
    projectUrl("shop.localhost", { https: true, port: 8443 }),
    "https://shop.localhost:8443",
  );
});

test("projectUrl: HTTP mit Port und Standard ohne Optionen", () => {
  assert.equal(projectUrl("shop.localhost", { port: 8080 }), "http://shop.localhost:8080");
  assert.equal(projectUrl("shop.localhost"), "http://shop.localhost");
});

test("projectUrl: Standard-Ports und unbekannter Port entfallen", () => {
  assert.equal(projectUrl("a.localhost", { https: true, port: 443 }), "https://a.localhost");
  assert.equal(projectUrl("a.localhost", { port: 80 }), "http://a.localhost");
  assert.equal(projectUrl("a.localhost", { https: true, port: null }), "https://a.localhost");
  // 443 ist bei HTTP kein Standard-Port und bleibt stehen.
  assert.equal(projectUrl("a.localhost", { port: 443 }), "http://a.localhost:443");
});

test("replaceProject ersetzt nur das Projekt mit gleicher ID", () => {
  const list = [
    { id: 1, https: false },
    { id: 2, https: false },
  ];
  const next = replaceProject(list, { id: 2, https: true });
  assert.deepEqual(next, [
    { id: 1, https: false },
    { id: 2, https: true },
  ]);
  assert.notEqual(next, list);
  assert.deepEqual(replaceProject(list, { id: 9, https: true }), list);
});

test("certutil-Pakete für die gängigen Distributionen", () => {
  assert.deepEqual(
    NSS_TOOL_COMMANDS.map((c) => c.command),
    ["sudo apt install libnss3-tools", "sudo dnf install nss-tools", "sudo pacman -S nss"],
  );
});

test("projectUrl: Port 0/undefined gilt als unbekannt, 80 bei HTTPS bleibt stehen", () => {
  assert.equal(projectUrl("a.localhost", { https: true, port: 0 }), "https://a.localhost");
  assert.equal(projectUrl("a.localhost", { https: true }), "https://a.localhost");
  assert.equal(projectUrl("a.localhost", { https: false, port: undefined }), "http://a.localhost");
  // 80 ist bei HTTPS kein Standard-Port.
  assert.equal(projectUrl("a.localhost", { https: true, port: 80 }), "https://a.localhost:80");
});

test("projectUrl mit Standard-HTTPS-Port aus DEFAULT_HTTPS_PORT", () => {
  assert.equal(DEFAULT_HTTPS_PORT, 8443);
  assert.equal(
    projectUrl("shop.localhost", { https: true, port: DEFAULT_HTTPS_PORT }),
    "https://shop.localhost:8443",
  );
});

test("Trust-Befehl ist einzeilig und wird mit Enter gesendet", () => {
  const command =
    "sudo cp '/home/u/ca/rootCA.pem' /usr/local/share/ca-certificates/taurigon.crt && sudo update-ca-certificates";
  assert.equal(startupInput(command), `${command}\r`);
});

/** Beispielbefehl wie vom Backend (Backslashes, einfache Anführungszeichen). */
const WIN_CMD =
  "certutil.exe -user -addstore Root '\\\\wsl.localhost\\Ubuntu\\home\\u\\.local\\share\\taurigon\\ca\\rootCA.pem'";

/** @param {Partial<import("./ssl.js").SslStatus>} over */
const wsl = (over = {}) =>
  status({
    is_wsl: true,
    windows_ca_command: WIN_CMD,
    windows_ca_installed: false,
    ...over,
  });

test("windowsCaView: nur unter WSL und vorhandener CA sichtbar", () => {
  assert.equal(windowsCaView(null).show, false);
  assert.equal(windowsCaView(status()).show, false);
  assert.equal(windowsCaView(wsl({ is_wsl: false })).show, false);
  assert.equal(windowsCaView(wsl({ ca_root: null })).show, false);
  assert.equal(windowsCaView(wsl({ ca_root: null })).canInstall, false);
  assert.equal(windowsCaView(wsl()).show, true);
});

test("windowsCaView: Zustand aus windows_ca_installed", () => {
  assert.equal(windowsCaView(wsl({ windows_ca_installed: true })).state, "installed");
  assert.equal(windowsCaView(wsl({ windows_ca_installed: false })).state, "missing");
  assert.equal(windowsCaView(wsl({ windows_ca_installed: null })).state, "unknown");
  assert.equal(windowsCaView(wsl({ windows_ca_installed: undefined })).state, "unknown");
  assert.equal(WINDOWS_CA_LABELS.installed, "In Windows eingetragen");
  assert.equal(WINDOWS_CA_LABELS.missing, "Noch nicht in Windows eingetragen");
  assert.equal(WINDOWS_CA_LABELS.unknown, "Nicht prüfbar");
});

test("windowsCaView: Button solange nicht eingetragen und nicht blockiert", () => {
  assert.equal(windowsCaView(wsl()).canInstall, true);
  assert.equal(windowsCaView(wsl({ windows_ca_installed: null })).canInstall, true);
  assert.equal(windowsCaView(wsl({ windows_ca_installed: true })).canInstall, false);
  // Der Befehl ist nur noch Anzeigetext; der Button hängt nicht davon ab.
  assert.equal(windowsCaView(wsl({ windows_ca_command: null })).canInstall, true);
  assert.equal(windowsCaView(wsl({ windows_ca_command: null })).command, null);
  assert.equal(windowsCaView(wsl({ windows_ca_command: "a\nb" })).canInstall, true);
  assert.equal(windowsCaView(wsl()).command, WIN_CMD);
});

test("windowsCaView: blocked_reason blendet den Button aus und liefert die Begründung", () => {
  const reason = "certutil.exe ist unter WSL nicht erreichbar (Interop deaktiviert).";
  const view = windowsCaView(wsl({ windows_ca_blocked_reason: reason }));
  assert.equal(view.show, true);
  assert.equal(view.canInstall, false);
  assert.equal(view.blockedReason, reason);
  assert.equal(view.command, WIN_CMD);
  assert.equal(windowsCaView(wsl({ windows_ca_blocked_reason: null })).blockedReason, null);
  assert.equal(windowsCaView(wsl({ windows_ca_blocked_reason: "" })).canInstall, true);
});

test("windowsCaView: Fingerabdruck", () => {
  const tp = "CFDD34AB 5CF1A3F5 0011AABB CCDDEEFF 01234567";
  assert.equal(windowsCaView(wsl({ ca_thumbprint: tp })).thumbprint, tp);
  assert.equal(windowsCaView(wsl({ ca_thumbprint: null })).thumbprint, null);
  assert.equal(windowsCaView(wsl()).thumbprint, null);
});

test("startupInput lässt den Windows-CA-Befehl unverändert durch", () => {
  assert.ok(WIN_CMD.includes("\\\\wsl.localhost\\"));
  assert.ok(WIN_CMD.includes("'"));
  assert.equal(startupInput(WIN_CMD), `${WIN_CMD}\r`);
});
