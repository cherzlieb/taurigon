<script>
  import "../app.css";
  import { onMount } from "svelte";
  import { theme } from "#lib/stores/theme";
  import { accent } from "#lib/stores/accent";
  import { systemInfo, ensureSystemInfo } from "#lib/stores/system";
  import { runAutostart, startBackgroundRefresh } from "#lib/stores/startup";
  import {
    windowMode,
    windowSizePreset,
    windowWidth,
    windowHeight,
    titlebar,
    uiScale,
  } from "#lib/stores/settings";
  import { resolveWindowSize } from "#lib/stores/preferences";
  import {
    applyWindowMode,
    applyTitlebar,
    applyUiScale,
    toggleFullscreen,
  } from "#lib/stores/window";
  import Sidebar from "#lib/components/Sidebar.svelte";
  import TitleBar from "#lib/components/TitleBar.svelte";
  import ConfirmDialog from "#lib/components/ConfirmDialog.svelte";
  import Toaster from "#lib/components/Toaster.svelte";
  import TerminalDock from "#lib/components/TerminalDock.svelte";
  import ImageProgress from "#lib/components/ImageProgress.svelte";
  import { startImageProgress } from "#lib/stores/imageProgress";

  onMount(() => {
    theme.init();
    accent.init();
    ensureSystemInfo();
    const stopProgress = startImageProgress();
    const stopRefresh = startBackgroundRefresh();
    return () => {
      stopProgress();
      stopRefresh();
    };
  });

  // Autostart, sobald eine nutzbare Engine gemeldet wird (einmalig).
  $: if ($systemInfo?.is_ready) runAutostart();

  // Fenster-Einstellungen anwenden (beim Start und bei jeder Änderung).
  $: applyTitlebar($titlebar);
  $: size = resolveWindowSize($windowSizePreset, $windowWidth, $windowHeight);
  $: applyWindowMode($windowMode, size.width, size.height);
  $: applyUiScale($uiScale);

  /** @param {KeyboardEvent} e */
  function onKeydown(e) {
    if (e.key === "F11") {
      e.preventDefault();
      toggleFullscreen();
    }
  }
</script>

<svelte:window on:keydown={onKeydown} />

<div class="flex h-screen flex-col overflow-hidden">
  {#if $titlebar === "custom"}
    <TitleBar />
  {/if}
  <div class="flex min-h-0 flex-1">
    <Sidebar />
    <div class="flex min-w-0 flex-1 flex-col">
      <!-- `relative`: absolut positionierte Elemente (z. B. `sr-only`) bleiben im
           Scrollbereich und verlängern nicht das Dokument. -->
      <div class="relative min-h-0 min-w-0 flex-1 overflow-y-auto">
        <slot />
      </div>
      <!-- Image-Download/-Build (gesteuert über stores/imageProgress.js) -->
      <ImageProgress />
      <!-- Terminal-Dock (Tabs, bleibt beim Seitenwechsel bestehen) -->
      <TerminalDock />
    </div>
  </div>
</div>

<!-- Globaler Bestätigungsdialog (gesteuert über stores/dialog.js) -->
<ConfirmDialog />

<!-- Globale Toast-Meldungen (gesteuert über stores/toast.js) -->
<Toaster />
