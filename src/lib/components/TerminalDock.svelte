<script>
  import { SquareTerminal, Plus, X, ChevronDown, ChevronUp } from "@lucide/svelte";
  import { terminalShell, terminalFontSize } from "#lib/stores/settings";
  import { terminalMode, terminalColors } from "#lib/stores/terminalColors";
  import {
    terminalSessions,
    activeTerminalId,
    terminalCollapsed,
    terminalHeight,
    openTerminal,
    closeTerminal,
    clampDockHeight,
  } from "#lib/stores/terminals";
  import Terminal from "#lib/components/Terminal.svelte";

  $: mode = $terminalMode;
  $: palette = $terminalColors;
  $: dark = mode === "dark";

  /** Höhe der Tab-Leiste in px. */
  const BAR = 38;

  // ---- Höhe per Ziehen ändern -------------------------------------------------

  let dragging = false;

  /** @param {PointerEvent} e */
  function startDrag(e) {
    dragging = true;
    /** @type {HTMLElement} */ (e.currentTarget).setPointerCapture(e.pointerId);
  }

  /** @param {PointerEvent} e */
  function onDrag(e) {
    if (!dragging) return;
    terminalHeight.set(clampDockHeight(window.innerHeight - e.clientY, window.innerHeight));
  }

  function endDrag() {
    dragging = false;
  }
</script>

{#if $terminalSessions.length > 0}
  <section
    class="flex shrink-0 flex-col border-t"
    class:border-gray-800={dark}
    class:border-gray-300={!dark}
    style="height: {$terminalCollapsed ? BAR : $terminalHeight}px;
           background: {palette.background}; color: {palette.foreground};"
    aria-label="Terminal"
  >
    <!-- Griff zum Ändern der Höhe -->
    {#if !$terminalCollapsed}
      <!-- svelte-ignore a11y-no-static-element-interactions -->
      <div
        class="h-1 shrink-0 cursor-row-resize bg-transparent hover:bg-accent-500/40"
        class:bg-accent-500={dragging}
        on:pointerdown={startDrag}
        on:pointermove={onDrag}
        on:pointerup={endDrag}
        on:pointercancel={endDrag}
      ></div>
    {/if}

    <!-- Tab-Leiste -->
    <div
      class="flex shrink-0 items-center gap-1 px-2"
      style="height: {$terminalCollapsed ? BAR : BAR - 4}px"
    >
      <SquareTerminal size={15} class="mx-1 shrink-0 opacity-60" />
      <div class="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
        {#each $terminalSessions as session (session.id)}
          {@const isActive = session.id === $activeTerminalId}
          <div
            class="group flex shrink-0 items-center rounded-md text-xs transition"
            style={isActive ? "background-color: color-mix(in srgb, currentColor 14%, transparent)" : ""}
          >
            <button
              class="max-w-40 truncate px-2.5 py-1.5"
              class:opacity-60={!isActive}
              on:click={() => {
                activeTerminalId.set(session.id);
                terminalCollapsed.set(false);
              }}
              title={session.cwd || "Home-Verzeichnis"}
            >
              {session.title}
            </button>
            <button
              class="mr-1 rounded-sm p-0.5 opacity-50 transition hover:opacity-100"
              on:click={() => closeTerminal(session.id)}
              aria-label="Terminal {session.title} schließen"
            >
              <X size={12} />
            </button>
          </div>
        {/each}
      </div>

      <button
        class="rounded-md p-1.5 opacity-60 transition hover:opacity-100"
        on:click={() => openTerminal("Terminal")}
        title="Neues Terminal (Home-Verzeichnis)"
        aria-label="Neues Terminal"
      >
        <Plus size={15} />
      </button>
      <button
        class="rounded-md p-1.5 opacity-60 transition hover:opacity-100"
        on:click={() => terminalCollapsed.update((c) => !c)}
        title={$terminalCollapsed ? "Terminal ausklappen" : "Terminal einklappen"}
        aria-label={$terminalCollapsed ? "Terminal ausklappen" : "Terminal einklappen"}
        aria-expanded={!$terminalCollapsed}
      >
        {#if $terminalCollapsed}
          <ChevronUp size={15} />
        {:else}
          <ChevronDown size={15} />
        {/if}
      </button>
    </div>

    <!-- Alle Sitzungen bleiben gemountet (Shell läuft weiter), nur eine sichtbar -->
    <div class="min-h-0 flex-1 overflow-hidden px-2 pb-2" class:hidden={$terminalCollapsed}>
      {#each $terminalSessions as session (session.id)}
        {@const isActive = session.id === $activeTerminalId}
        <div class="h-full" class:hidden={!isActive}>
          <Terminal
            sessionId={session.id}
            cwd={session.cwd}
            command={session.command ?? ""}
            shell={$terminalShell}
            fontSize={$terminalFontSize}
            {mode}
            active={isActive && !$terminalCollapsed}
          />
        </div>
      {/each}
    </div>
  </section>
{/if}
