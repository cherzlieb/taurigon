<script>
  import { tick } from "svelte";
  import { RotateCw, ScrollText, X } from "@lucide/svelte";
  import CopyButton from "#lib/components/CopyButton.svelte";
  import { terminalColors } from "#lib/stores/terminalColors";
  import { fetchLogs } from "#lib/stores/services";

  /**
   * Container, dessen Logs gezeigt werden (`null` = Dialog geschlossen).
   * `id` ist die Dienst- bzw. Web-Komponenten-Kennung.
   * @type {{ id: string; title: string } | null}
   */
  export let target = null;

  const TAIL = 200;

  let text = "";
  /** @type {string | null} */
  let error = null;
  let loading = false;
  /** @type {HTMLPreElement | undefined} */
  let pre;
  /** Verhindert, dass eine späte Antwort für einen anderen Container landet. */
  let requestId = 0;

  // Bei jedem neuen Ziel laden.
  $: if (target) load(target.id);

  /** @param {string} id */
  async function load(id) {
    const mine = ++requestId;
    loading = true;
    error = null;
    try {
      const result = await fetchLogs(id, TAIL);
      if (mine !== requestId) return;
      text = result;
      await tick();
      if (pre) pre.scrollTop = pre.scrollHeight;
    } catch (e) {
      if (mine !== requestId) return;
      text = "";
      error = String(e);
    } finally {
      if (mine === requestId) loading = false;
    }
  }

  function close() {
    requestId++;
    target = null;
  }

  /** @param {KeyboardEvent} e */
  function onKeydown(e) {
    if (e.key === "Escape" && target) close();
  }
</script>

<svelte:window on:keydown={onKeydown} />

{#if target}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
    on:click={close}
  >
    <div
      class="flex max-h-[80vh] w-full max-w-3xl flex-col rounded-xl border
             border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900"
      role="dialog"
      aria-modal="true"
      aria-labelledby="log-title"
      tabindex="-1"
      on:click|stopPropagation
    >
      <div
        class="flex items-center justify-between gap-3 border-b border-gray-200
               px-4 py-3 dark:border-gray-800"
      >
        <h3 id="log-title" class="flex items-center gap-2 font-semibold">
          <ScrollText size={17} /> Logs – {target.title}
        </h3>
        <div class="flex items-center gap-1">
          <CopyButton value={text} label="Logs" size={15} />
          <button
            class="rounded-md p-1 text-gray-500 transition hover:bg-gray-200
                   disabled:opacity-50 dark:hover:bg-gray-800"
            on:click={() => target && load(target.id)}
            disabled={loading}
            title="Aktualisieren"
            aria-label="Logs aktualisieren"
          >
            <RotateCw size={15} class={loading ? "animate-spin" : ""} />
          </button>
          <button
            class="rounded-md p-1 text-gray-500 transition hover:bg-gray-200
                   dark:hover:bg-gray-800"
            on:click={close}
            aria-label="Schließen"
          >
            <X size={17} />
          </button>
        </div>
      </div>

      <div class="min-h-0 flex-1 p-3">
        {#if error}
          <p class="p-2 text-sm text-status-stopped">{error}</p>
        {:else}
          <pre
            bind:this={pre}
            class="h-[55vh] overflow-auto rounded-lg border border-gray-200 p-3
                   font-mono text-xs leading-relaxed whitespace-pre-wrap
                   dark:border-gray-800"
            style="background: {$terminalColors.background}; color: {$terminalColors.foreground}"
          >{#if text}{text}{:else if loading}Wird geladen …{:else}Keine Log-Ausgabe.{/if}</pre>
        {/if}
        <p class="mt-2 text-xs text-gray-500">
          Letzte {TAIL} Zeilen, älteste zuerst.
        </p>
      </div>
    </div>
  </div>
{/if}
