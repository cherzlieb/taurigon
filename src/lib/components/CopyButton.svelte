<script>
  import { onDestroy } from "svelte";
  import { Copy, Check } from "@lucide/svelte";
  import { toast } from "#lib/stores/toast";

  /** Text, der in die Zwischenablage kopiert wird. */
  export let value;
  /** Beschriftung für Tooltip und Screenreader (z. B. „Passwort“). */
  export let label = "Wert";
  /** Icon-Größe in px. */
  export let size = 14;

  let copied = false;
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;

  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      copied = true;
      clearTimeout(timer);
      timer = setTimeout(() => (copied = false), 1500);
    } catch (e) {
      console.error("Kopieren fehlgeschlagen:", e);
      toast.error(`${label} konnte nicht kopiert werden.`);
    }
  }

  onDestroy(() => clearTimeout(timer));
</script>

<button
  type="button"
  class="inline-flex items-center justify-center rounded-md p-1 text-gray-500
         transition hover:bg-gray-200 hover:text-gray-800
         dark:hover:bg-gray-800 dark:hover:text-gray-200"
  on:click={copy}
  title="{label} kopieren"
  aria-label="{label} kopieren"
>
  {#if copied}
    <Check {size} class="text-status-running" />
  {:else}
    <Copy {size} />
  {/if}
</button>
