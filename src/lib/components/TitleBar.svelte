<script>
  import { onMount, onDestroy } from "svelte";
  import { Minus, Square, Copy, X } from "@lucide/svelte";
  import {
    minimizeWindow,
    toggleMaximizeWindow,
    closeWindow,
    watchMaximized,
  } from "#lib/stores/window";

  let maximized = false;
  /** @type {(() => void) | undefined} */
  let unwatch;
  let destroyed = false;

  onMount(async () => {
    const off = await watchMaximized((m) => (maximized = m));
    if (destroyed) off();
    else unwatch = off;
  });
  onDestroy(() => {
    destroyed = true;
    unwatch?.();
  });

  const button =
    "flex h-full w-11 items-center justify-center text-gray-500 transition " +
    "hover:bg-gray-200 hover:text-gray-900 dark:text-gray-400 " +
    "dark:hover:bg-gray-800 dark:hover:text-gray-100";
</script>

<!-- Eigene Titelleiste: der freie Bereich ist der Ziehgriff (Doppelklick = maximieren). -->
<header
  class="flex h-9 shrink-0 items-center border-b border-gray-200 bg-white
         select-none dark:border-gray-800 dark:bg-gray-900"
>
  <div data-tauri-drag-region class="flex h-full flex-1 items-center gap-2 px-3">
    <img
      src="/taurigon-icon.png"
      alt=""
      class="pointer-events-none h-4 w-4 object-contain"
    />
    <span class="pointer-events-none text-xs font-medium text-gray-500">
      Taurigon
    </span>
  </div>
  <div class="flex h-full">
    <button class={button} on:click={minimizeWindow} title="Minimieren" aria-label="Minimieren">
      <Minus size={15} />
    </button>
    <button
      class={button}
      on:click={toggleMaximizeWindow}
      title={maximized ? "Wiederherstellen" : "Maximieren"}
      aria-label={maximized ? "Wiederherstellen" : "Maximieren"}
    >
      {#if maximized}
        <Copy size={13} />
      {:else}
        <Square size={13} />
      {/if}
    </button>
    <button
      class="{button} hover:bg-status-stopped! hover:text-white!"
      on:click={closeWindow}
      title="Schließen"
      aria-label="Schließen"
    >
      <X size={16} />
    </button>
  </div>
</header>
