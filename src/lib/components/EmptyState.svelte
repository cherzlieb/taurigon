<script>
  /** Überschrift. */
  export let title;
  /** Erläuternder Text (optional). */
  export let text = "";
  /** Kompakte Variante (weniger Innenabstand, z. B. innerhalb einer Karte). */
  export let compact = false;
</script>

<div
  class="flex flex-col items-center justify-center rounded-xl border
         border-dashed border-gray-300 text-center dark:border-gray-700
         {compact ? 'gap-2 px-4 py-6' : 'gap-3 px-4 py-14'}"
>
  {#if $$slots.icon}
    <div class="text-gray-400"><slot name="icon" /></div>
  {/if}
  <p class="font-medium text-gray-600 dark:text-gray-300">{title}</p>
  {#if text}
    <p class="max-w-md text-sm text-gray-500">{text}</p>
  {/if}
  {#if $$slots.default}
    <div class="mt-1"><slot /></div>
  {/if}
</div>
