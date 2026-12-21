<script>
  import { onMount, onDestroy, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { RotateCw } from "@lucide/svelte";
  import { terminalPalette } from "#lib/stores/preferences";
  import { startupInput } from "#lib/stores/terminals";

  /** @typedef {import("@tauri-apps/api/event").UnlistenFn} UnlistenFn */

  /** Startverzeichnis ("" = Home). */
  export let cwd = "";
  /** Eindeutige Session-ID. */
  export let sessionId;
  /** Shell ("" = Standard des Systems). */
  export let shell = "";
  /** Schriftgröße in px. */
  export let fontSize = 13;
  /**
   * Aufgelöstes Farbschema.
   * @type {"light" | "dark"}
   */
  export let mode = "dark";
  /** Ist dieses Terminal gerade sichtbar (aktiver Tab, Dock aufgeklappt)? */
  export let active = true;
  /**
   * Startbefehl, der nach dem ersten Start der Shell einmal eingegeben wird
   * ("" = keiner). Bei „Neu starten“ wird er nicht wiederholt.
   */
  export let command = "";

  /** @type {HTMLDivElement} */
  let el;
  /** @type {import("@xterm/xterm").Terminal | undefined} */
  let term;
  /** @type {import("@xterm/addon-fit").FitAddon | undefined} */
  let fit;
  /** @type {UnlistenFn | undefined} */
  let unlistenOutput;
  /** @type {UnlistenFn | undefined} */
  let unlistenClosed;
  /** @type {ResizeObserver | undefined} */
  let observer;
  let destroyed = false;
  /** Ist der Shell-Prozess beendet? */
  let exited = false;
  /** Wurde der Startbefehl schon gesendet? */
  let commandSent = false;

  /** Passt das Terminal an die Containergröße an (nur wenn sichtbar). */
  function refit() {
    if (!term || !fit || !el || el.clientWidth === 0 || el.clientHeight === 0) {
      return;
    }
    try {
      fit.fit();
    } catch (e) {
      console.error("Terminal-Größe anpassen fehlgeschlagen:", e);
    }
  }

  /**
   * Tippt den Startbefehl einmalig in die Shell. Die PTY puffert die
   * Eingabe, bis die Shell bereit ist; der Nutzer sieht Befehl und Ausgabe
   * (z. B. eine sudo-Passwortabfrage) wie selbst eingegeben.
   */
  function sendStartupCommand() {
    if (commandSent) return;
    commandSent = true;
    const data = startupInput(command);
    if (!data) return;
    invoke("cmd_terminal_write", { sessionId, data }).catch((e) => {
      term?.write(`\r\n\x1b[31m${String(e)}\x1b[0m\r\n`);
    });
  }

  /** Startet die Shell im Backend und meldet die aktuelle Größe. */
  async function startShell() {
    if (!term) return;
    try {
      await invoke("cmd_terminal_open", {
        sessionId,
        cwd,
        shell: shell || null,
      });
      refit();
      invoke("cmd_terminal_resize", {
        sessionId,
        rows: term.rows,
        cols: term.cols,
      }).catch(() => {});
      sendStartupCommand();
    } catch (e) {
      term.write(`\r\n\x1b[31m${String(e)}\x1b[0m\r\n`);
      exited = true;
    }
  }

  /** Startet die beendete Shell neu (gleiche Sitzung, leerer Bildschirm). */
  async function restart() {
    if (!term) return;
    exited = false;
    term.reset();
    await startShell();
    term.focus();
  }

  /**
   * Strg+Umschalt+C/V kopieren/einfügen (Strg+C bleibt Abbruch der Shell).
   * @param {KeyboardEvent} e
   * @returns {boolean} false = Taste hier behandelt, nicht an die Shell.
   */
  function handleKey(e) {
    if (e.type !== "keydown" || !e.ctrlKey || !e.shiftKey) return true;
    if (e.code === "KeyC") {
      const text = term?.getSelection();
      if (text) navigator.clipboard.writeText(text).catch(() => {});
      return false;
    }
    if (e.code === "KeyV") {
      navigator.clipboard
        .readText()
        .then((text) => term?.paste(text))
        .catch(() => {});
      return false;
    }
    return true;
  }

  /**
   * Übernimmt Schriftgröße und Farbschema in ein laufendes Terminal.
   * (Bewusst keine `$:`-Mutation von `term`: Svelte würde sonst das ganze
   * xterm-Objekt tief auslesen.)
   * @param {number} size
   * @param {"light" | "dark"} scheme
   */
  function applyAppearance(size, scheme) {
    if (!term) return;
    term.options.fontSize = size;
    term.options.theme = terminalPalette(scheme);
    tick().then(refit);
  }
  $: applyAppearance(fontSize, mode);

  /** Beim Einblenden neu anpassen und fokussieren. */
  /** @param {boolean} visible */
  function onActive(visible) {
    if (!term || !visible) return;
    tick().then(() => {
      refit();
      term?.focus();
    });
  }
  $: onActive(active);

  onMount(async () => {
    // xterm erst beim ersten Terminal laden (hält den App-Start schlank).
    const [{ Terminal }, { FitAddon }] = await Promise.all([
      import("@xterm/xterm"),
      import("@xterm/addon-fit"),
    ]);
    if (destroyed) return;
    term = new Terminal({
      fontSize,
      fontFamily: 'ui-monospace, "Cascadia Code", "Fira Code", monospace',
      cursorBlink: true,
      theme: terminalPalette(mode),
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    term.attachCustomKeyEventHandler(handleKey);
    term.open(el);
    refit();

    term.onData((data) => {
      if (!exited) invoke("cmd_terminal_write", { sessionId, data });
    });
    term.onResize(({ rows, cols }) => {
      invoke("cmd_terminal_resize", { sessionId, rows, cols }).catch(() => {});
    });

    const offOutput = await listen(
      "terminal-output",
      /** @param {import("@tauri-apps/api/event").Event<{ sessionId: string; data: string }>} event */
      (event) => {
        if (event.payload.sessionId === sessionId) {
          term?.write(event.payload.data);
        }
      },
    );
    const offClosed = await listen("terminal-closed", (event) => {
      if (event.payload === sessionId) {
        exited = true;
        term?.write("\r\n\x1b[90m[Prozess beendet]\x1b[0m\r\n");
      }
    });
    if (destroyed) {
      offOutput();
      offClosed();
      return;
    }
    unlistenOutput = offOutput;
    unlistenClosed = offClosed;

    // Größenänderungen des Containers (Fenster, Dock-Höhe, Tab-Wechsel).
    observer = new ResizeObserver(refit);
    observer.observe(el);

    await startShell();
    if (active) term.focus();
  });

  onDestroy(() => {
    destroyed = true;
    observer?.disconnect();
    unlistenOutput?.();
    unlistenClosed?.();
    invoke("cmd_terminal_close", { sessionId }).catch(() => {});
    term?.dispose();
  });
</script>

<div class="relative h-full w-full">
  <div bind:this={el} class="h-full w-full"></div>

  {#if exited}
    <button
      class="absolute top-2 right-3 flex items-center gap-1.5 rounded-md
             bg-accent-600 px-2.5 py-1.5 text-xs font-medium text-white
             shadow-sm transition hover:bg-accent-500"
      on:click={restart}
    >
      <RotateCw size={13} /> Neu starten
    </button>
  {/if}
</div>
