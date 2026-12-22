<script>
  import { CircleCheck, CircleX, Info, X } from "@lucide/svelte";
  import { toasts, dismissToast } from "#lib/stores/toast";
</script>

<!-- Globale Toast-Anzeige (gesteuert über stores/toast.js) -->
<div
  class="pointer-events-none fixed right-4 bottom-4 z-[60] flex w-80 max-w-[calc(100vw-2rem)] flex-col gap-2"
  aria-live="polite"
>
  {#each $toasts as t (t.id)}
    <div
      class="pointer-events-auto flex items-start gap-2.5 rounded-lg border
             bg-white p-3 text-sm shadow-lg dark:bg-gray-900
             {t.kind === 'error'
        ? 'border-status-stopped/40'
        : t.kind === 'success'
          ? 'border-status-running/40'
          : 'border-gray-200 dark:border-gray-700'}"
      role={t.kind === "error" ? "alert" : "status"}
    >
      {#if t.kind === "error"}
        <CircleX size={18} class="mt-0.5 shrink-0 text-status-stopped" />
      {:else if t.kind === "success"}
        <CircleCheck size={18} class="mt-0.5 shrink-0 text-status-running" />
      {:else}
        <Info size={18} class="mt-0.5 shrink-0 text-gray-500" />
      {/if}
      <p class="max-h-48 min-w-0 flex-1 overflow-y-auto break-words whitespace-pre-line">{t.message}</p>
      <button
        class="shrink-0 rounded-sm p-0.5 text-gray-400 transition
               hover:bg-gray-100 dark:hover:bg-gray-800"
        on:click={() => dismissToast(t.id)}
        aria-label="Meldung schließen"
      >
        <X size={14} />
      </button>
    </div>
  {/each}
</div>
