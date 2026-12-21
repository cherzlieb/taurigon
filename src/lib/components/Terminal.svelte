<script>
  import { onMount, onDestroy } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  // import "@xterm/xterm/css/xterm.css";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";

  /** @typedef {import("@tauri-apps/api/event").UnlistenFn} UnlistenFn */

  /**
   * Arbeitsverzeichnis (Projektpfad).
   * @type {string}
   */
  export let cwd;
  /**
   * Eindeutige Session-ID.
   * @type {string}
   */
  export let sessionId;

  /** @type {HTMLDivElement} */
  let el;
  /** @type {Terminal} */
  let term;
  /** @type {FitAddon} */
  let fit;
  /** @type {UnlistenFn | undefined} */
  let unlistenOutput;
  /** @type {UnlistenFn | undefined} */
  let unlistenClosed;
  /** @type {(() => void) | undefined} */
  let onWinResize;

  onMount(async () => {
    // xterm initialisieren.
    term = new Terminal({
      fontSize: 13,
      fontFamily: 'ui-monospace, "Cascadia Code", "Fira Code", monospace',
      cursorBlink: true,
      theme: {
        background: "#0a0a0a",
        foreground: "#e5e5e5",
        cursor: "#e5e5e5",
      },
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    term.open(el);
    fit.fit();

    // Output-Events vom Backend → ins Terminal schreiben.
    unlistenOutput = await listen(
      "terminal-output",
      /** @param {import("@tauri-apps/api/event").Event<{ sessionId: string; data: string }>} event */
      (event) => {
        if (event.payload.sessionId === sessionId) {
          term.write(event.payload.data);
        }
      },
    );

    // Session-Ende signalisieren.
    unlistenClosed = await listen("terminal-closed", (event) => {
      if (event.payload === sessionId) {
        term.write("\r\n\x1b[90m[Prozess beendet]\x1b[0m\r\n");
      }
    });

    // Tastatureingaben → ans Backend.
    term.onData((data) => {
      invoke("cmd_terminal_write", { sessionId, data });
    });

    // Terminal-Resize → PTY-Größe anpassen.
    term.onResize(({ rows, cols }) => {
      invoke("cmd_terminal_resize", { sessionId, rows, cols });
    });

    // Backend-Session starten.
    await invoke("cmd_terminal_open", { sessionId, cwd });

    // Initiale Größe ans Backend melden.
    fit.fit();
    invoke("cmd_terminal_resize", {
      sessionId,
      rows: term.rows,
      cols: term.cols,
    });

    // Bei Fensteränderung neu anpassen.
    onWinResize = () => fit.fit();
    window.addEventListener("resize", onWinResize);

    term.focus();
  });

  onDestroy(() => {
    if (onWinResize) window.removeEventListener("resize", onWinResize);
    unlistenOutput?.();
    unlistenClosed?.();
    invoke("cmd_terminal_close", { sessionId }).catch(() => {});
    term?.dispose();
  });
</script>

<div bind:this={el} class="h-full w-full"></div>
