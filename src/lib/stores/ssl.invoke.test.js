/**
 * Vertragstests Frontend ↔ Backend für HTTPS/SSL: Welche Tauri-Commands
 * werden mit welchen Argumenten aufgerufen?
 *
 * Statt der echten Tauri-Brücke wird `window.__TAURI_INTERNALS__.invoke`
 * durch einen Stub ersetzt, der alle Aufrufe protokolliert. Die erwarteten
 * Namen/Parameter entsprechen den Rust-Signaturen in
 * src-tauri/src/commands.rs (Tauri wandelt snake_case → camelCase).
 *
 *   bun test src/lib/stores/ssl.invoke.test.js
 */
import { test, beforeEach, after } from "node:test";
import assert from "node:assert/strict";
import { get } from "svelte/store";

/** @type {{ cmd: string; args: any }[]} */
let calls = [];
/** Antworten je Command (Funktion oder Wert); fehlend → `null`. */
/** @type {Record<string, any>} */
let responses = {};

const hadWindow = "window" in globalThis;
const previousWindow = /** @type {any} */ (globalThis).window;

/** @type {any} */ (globalThis).window = {
  ...(previousWindow ?? {}),
  __TAURI_INTERNALS__: {
    /** @param {string} cmd @param {any} args */
    invoke: async (cmd, args = {}) => {
      calls.push({ cmd, args });
      const r = responses[cmd];
      if (typeof r === "function") return r(args);
      return r ?? null;
    },
  },
};

after(() => {
  if (hadWindow) /** @type {any} */ (globalThis).window = previousWindow;
  else delete (/** @type {any} */ (globalThis).window);
});

const ssl = await import("./ssl.js");
const projectsStore = await import("./projects.js");
const services = await import("./services.js");
const terminals = await import("./terminals.js");

/** Projekt-DTO wie vom Backend (`Project` in projects/model.rs). */
const project = (https = false) => ({
  id: 1,
  name: "shop",
  domain: "shop.localhost",
  project_type: "php",
  php_version: "8.3",
  path: "/tmp/shop",
  created_at: "",
  https,
});

beforeEach(() => {
  calls = [];
  responses = {
    cmd_list_services: [],
    cmd_service_status_all: [],
    cmd_list_web_components: [],
    cmd_web_status: true,
    cmd_proxy_port: 8080,
    cmd_proxy_https_port: 8443,
  };
  ssl.httpsBusy.set({});
  ssl.sslStatus.set(null);
  ssl.sslError.set(null);
  ssl.windowsCaBusy.set(false);
});

/** @param {string} cmd */
const callsOf = (cmd) => calls.filter((c) => c.cmd === cmd);

test("setProjectHttps(true) ruft cmd_project_enable_https mit { name }", async () => {
  responses.cmd_project_enable_https = () => project(true);
  const result = await ssl.setProjectHttps("shop", true);
  assert.deepEqual(calls, [
    { cmd: "cmd_project_enable_https", args: { name: "shop" } },
  ]);
  assert.equal(result?.https, true);
  assert.equal(get(ssl.httpsBusy).shop, false);
});

test("setProjectHttps(false) ruft cmd_project_disable_https mit { name }", async () => {
  responses.cmd_project_disable_https = () => project(false);
  const result = await ssl.setProjectHttps("shop", false);
  assert.deepEqual(calls, [
    { cmd: "cmd_project_disable_https", args: { name: "shop" } },
  ]);
  assert.equal(result?.https, false);
});

test("setProjectHttps liefert null bei Backend-Fehler und gibt die Sperre frei", async () => {
  responses.cmd_project_enable_https = () => {
    throw "Die lokale CA ist defekt.";
  };
  const original = console.error;
  console.error = () => {};
  try {
    assert.equal(await ssl.setProjectHttps("shop", true), null);
  } finally {
    console.error = original;
  }
  assert.equal(get(ssl.httpsBusy).shop, false);
});

test("setProjectHttps ignoriert Doppelklicks, solange das Projekt beschäftigt ist", async () => {
  ssl.httpsBusy.set({ shop: true });
  assert.equal(await ssl.setProjectHttps("shop", true), null);
  assert.equal(calls.length, 0);
  // Andere Projekte sind nicht gesperrt.
  responses.cmd_project_enable_https = () => ({ ...project(true), id: 2, name: "blog" });
  assert.equal((await ssl.setProjectHttps("blog", true))?.name, "blog");
});

test("loadSslStatus ruft cmd_ssl_status ohne Argumente und übernimmt das DTO", async () => {
  const dto = {
    ca_root: "/home/u/.local/share/taurigon/ca",
    system_trusted: false,
    nss_trusted: false,
  };
  responses.cmd_ssl_status = dto;
  await ssl.loadSslStatus();
  assert.deepEqual(calls, [{ cmd: "cmd_ssl_status", args: {} }]);
  assert.deepEqual(get(ssl.sslStatus), dto);
  assert.equal(ssl.sslState(get(ssl.sslStatus)), "untrusted");
  assert.equal(get(ssl.sslLoading), false);
});

test("loadSslStatus merkt sich den Fehler", async () => {
  responses.cmd_ssl_status = () => {
    throw "kaputt";
  };
  const original = console.error;
  console.error = () => {};
  try {
    await ssl.loadSslStatus();
  } finally {
    console.error = original;
  }
  assert.equal(get(ssl.sslError), "kaputt");
  assert.equal(get(ssl.sslLoading), false);
});

test("loadProxyHttpsPort ruft cmd_proxy_https_port und setzt den Store", async () => {
  responses.cmd_proxy_https_port = 9443;
  assert.equal(await projectsStore.loadProxyHttpsPort(), 9443);
  assert.deepEqual(calls, [{ cmd: "cmd_proxy_https_port", args: {} }]);
  assert.equal(get(projectsStore.proxyHttpsPort), 9443);
});

test("openProject mit HTTPS öffnet https://…:<HTTPS-Port>", async () => {
  projectsStore.webRunning.set(true);
  responses.cmd_proxy_https_port = 9443;
  await projectsStore.openProject("shop.localhost", true);
  assert.deepEqual(callsOf("cmd_proxy_port"), []);
  assert.deepEqual(callsOf("cmd_open_url"), [
    { cmd: "cmd_open_url", args: { url: "https://shop.localhost:9443" } },
  ]);
  assert.equal(get(projectsStore.proxyHttpsPort), 9443);
});

test("openProject ohne HTTPS bleibt bei http://…:<HTTP-Port>", async () => {
  projectsStore.webRunning.set(true);
  await projectsStore.openProject("shop.localhost");
  assert.deepEqual(callsOf("cmd_proxy_https_port"), []);
  assert.deepEqual(callsOf("cmd_open_url"), [
    { cmd: "cmd_open_url", args: { url: "http://shop.localhost:8080" } },
  ]);
});

test("setProxyHttpsPort ruft cmd_set_proxy_https_port mit { port } und lädt neu", async () => {
  assert.equal(await services.setProxyHttpsPort(9443), null);
  assert.deepEqual(callsOf("cmd_set_proxy_https_port"), [
    { cmd: "cmd_set_proxy_https_port", args: { port: 9443 } },
  ]);
  // HTTP-Port bleibt unberührt.
  assert.deepEqual(callsOf("cmd_set_proxy_port"), []);
  // refreshAll lädt auch den HTTPS-Port neu.
  assert.equal(callsOf("cmd_proxy_https_port").length, 1);
  assert.equal(get(services.proxyPortSaving), false);
});

test("setProxyHttpsPort liefert die Backend-Meldung bei Fehler", async () => {
  responses.cmd_set_proxy_https_port = () => {
    throw "Port 8080 wird bereits von Nginx-Proxy genutzt. Bitte einen anderen Port wählen.";
  };
  const original = console.error;
  console.error = () => {};
  let message;
  try {
    message = await services.setProxyHttpsPort(8080);
  } finally {
    console.error = original;
  }
  assert.match(String(message), /Nginx-Proxy/);
  assert.equal(get(services.proxyPortSaving), false);
});

test("setProxyHttpsPort ist gesperrt, solange der Webserver beschäftigt ist", async () => {
  projectsStore.webBusy.set(true);
  try {
    assert.notEqual(await services.setProxyHttpsPort(9443), null);
    assert.deepEqual(callsOf("cmd_set_proxy_https_port"), []);
  } finally {
    projectsStore.webBusy.set(false);
  }
});

test("openTerminal übernimmt den Startbefehl (CA eintragen)", () => {
  const command = "sudo trust anchor '/home/u/ca/rootCA.pem'";
  const before = get(terminals.terminalSessions).length;
  const id = terminals.openTerminal("CA", "", { command });
  const session = get(terminals.terminalSessions).find((s) => s.id === id);
  assert.equal(session?.command, command);
  assert.equal(session?.cwd, "");
  assert.equal(get(terminals.activeTerminalId), id);
  assert.equal(get(terminals.terminalCollapsed), false);
  assert.equal(get(terminals.terminalSessions).length, before + 1);
  assert.equal(terminals.startupInput(session?.command), `${command}\r`);

  // Ohne Startbefehl: kein `command`-Feld → Terminal.svelte sendet nichts.
  const plain = terminals.openTerminal("shell");
  const plainSession = get(terminals.terminalSessions).find((s) => s.id === plain);
  assert.equal("command" in /** @type {object} */ (plainSession), false);
  assert.equal(terminals.startupInput(plainSession?.command), "");

  terminals.closeTerminal(id);
  terminals.closeTerminal(plain);
});

test("loadSslStatus({ refresh: true }) ruft cmd_ssl_status mit { refresh: true }", async () => {
  const dto = {
    ca_root: "/home/u/.local/share/taurigon/ca",
    is_wsl: true,
    windows_ca_command:
      "certutil.exe -user -addstore Root '\\\\wsl.localhost\\Ubuntu\\home\\u\\.local\\share\\taurigon\\ca\\rootCA.pem'",
    windows_ca_installed: null,
  };
  responses.cmd_ssl_status = dto;
  await ssl.loadSslStatus({ refresh: true });
  assert.deepEqual(calls, [{ cmd: "cmd_ssl_status", args: { refresh: true } }]);
  assert.deepEqual(get(ssl.sslStatus), dto);
  const view = ssl.windowsCaView(get(ssl.sslStatus));
  assert.equal(view.show, true);
  assert.equal(view.state, "unknown");
  assert.equal(view.canInstall, true);
});

test("ensureSslStatus lädt ohne refresh (Backend-Cache bleibt aktiv)", async () => {
  responses.cmd_ssl_status = { ca_root: null, ca_error: "defekt" };
  await ssl.ensureSslStatus();
  assert.deepEqual(calls, [{ cmd: "cmd_ssl_status", args: {} }]);
});

/** SslStatus unter WSL (wie vom Backend). */
const wslStatus = (over = {}) => ({
  ca_root: "/home/u/.local/share/taurigon/ca",
  is_wsl: true,
  windows_ca_command:
    "certutil.exe -user -addstore Root '\\\\wsl.localhost\\Ubuntu\\home\\u\\.local\\share\\taurigon\\ca\\rootCA.pem'",
  windows_ca_installed: false,
  windows_ca_blocked_reason: null,
  ca_thumbprint: "CFDD34AB 5CF1A3F5 0011AABB CCDDEEFF 01234567",
  ...over,
});

test("installWindowsCa ruft cmd_install_windows_ca ohne Argumente und übernimmt den Status", async () => {
  ssl.sslStatus.set(wslStatus());
  ssl.sslError.set("alt");
  const after = wslStatus({ windows_ca_installed: true });
  responses.cmd_install_windows_ca = () => after;
  assert.equal(await ssl.installWindowsCa(), true);
  assert.deepEqual(calls, [{ cmd: "cmd_install_windows_ca", args: {} }]);
  assert.deepEqual(get(ssl.sslStatus), after);
  assert.equal(get(ssl.sslError), null);
  assert.equal(ssl.windowsCaView(get(ssl.sslStatus)).canInstall, false);
  assert.equal(get(ssl.windowsCaBusy), false);
});

test("installWindowsCa: Fehler lässt den Status unverändert und gibt die Sperre frei", async () => {
  const before = wslStatus();
  ssl.sslStatus.set(before);
  responses.cmd_install_windows_ca = () => {
    throw "Der Windows-Dialog wurde abgebrochen.";
  };
  const original = console.error;
  console.error = () => {};
  try {
    assert.equal(await ssl.installWindowsCa(), false);
  } finally {
    console.error = original;
  }
  assert.deepEqual(get(ssl.sslStatus), before);
  assert.equal(get(ssl.windowsCaBusy), false);
});

test("installWindowsCa ignoriert Doppelklicks, solange ein Aufruf läuft", async () => {
  /** @type {(v: any) => void} */
  let resolve = () => {};
  responses.cmd_install_windows_ca = () => new Promise((r) => (resolve = r));
  const first = ssl.installWindowsCa();
  assert.equal(get(ssl.windowsCaBusy), true);
  assert.equal(await ssl.installWindowsCa(), false);
  assert.equal(callsOf("cmd_install_windows_ca").length, 1);
  resolve(wslStatus({ windows_ca_installed: true }));
  assert.equal(await first, true);
  assert.equal(get(ssl.windowsCaBusy), false);
});

test("installNssCa ruft cmd_install_nss_ca und übernimmt den Status", async () => {
  const after = { ca_root: "/x", nss_trusted: true };
  responses.cmd_install_nss_ca = after;
  assert.equal(await ssl.installNssCa(), true);
  assert.deepEqual(calls, [{ cmd: "cmd_install_nss_ca", args: {} }]);
  assert.deepEqual(get(ssl.sslStatus), after);
  assert.equal(get(ssl.nssCaBusy), false);
});
