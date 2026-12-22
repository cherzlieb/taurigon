<script>
  import { Download, Hammer } from "@lucide/svelte";
  import { imageTasks } from "#lib/stores/imageProgress";

  const LABEL = { pull: "Image wird heruntergeladen", build: "Image wird gebaut" };

  // Nur Beginn/Wechsel der Vorgänge ansagen, nicht jede Ausgabezeile.
  $: announcement = $imageTasks.map((t) => `${LABEL[t.phase]}: ${t.image}`).join(". ");
</script>

<!-- Muss dauerhaft im DOM sein, damit Screenreader Änderungen bemerken. -->
<p class="sr-only" role="status">{announcement}</p>

<!-- Im Seitenfluss (nicht schwebend), damit nichts verdeckt wird. -->
{#if $imageTasks.length > 0}
  <section
    class="max-h-40 shrink-0 overflow-y-auto border-t border-gray-200 bg-white
           dark:border-gray-800 dark:bg-gray-900"
    aria-label="Image-Fortschritt"
  >
    <ul class="divide-y divide-gray-200 dark:divide-gray-800">
      {#each $imageTasks as task (task.key)}
        {@const steps = task.step !== null && task.total !== null}
        <li class="px-4 py-2">
          <div class="flex items-center gap-2 text-sm">
            {#if task.phase === "build"}
              <Hammer size={15} class="shrink-0 text-accent" />
            {:else}
              <Download size={15} class="shrink-0 text-accent" />
            {/if}
            <span class="shrink-0 font-medium">{LABEL[task.phase]}</span>
            <span
              class="min-w-0 flex-1 truncate text-gray-600 dark:text-gray-400"
              title={task.image}
            >
              {task.image}
            </span>
            {#if steps}
              <span class="shrink-0 text-xs text-gray-600 tabular-nums dark:text-gray-400">
                Schritt {task.step} von {task.total}
              </span>
            {/if}
          </div>

          <div
            class="mt-1.5 h-1 overflow-hidden rounded-full bg-gray-200 dark:bg-gray-700"
            role="progressbar"
            aria-label="{LABEL[task.phase]}: {task.image}"
            aria-valuemin={steps ? 0 : undefined}
            aria-valuemax={steps ? task.total : undefined}
            aria-valuenow={steps ? Math.min(task.step ?? 0, task.total ?? 0) : undefined}
            aria-valuetext={steps ? `Schritt ${task.step} von ${task.total}` : undefined}
          >
            {#if steps}
              <div
                class="h-full rounded-full bg-accent transition-[width] motion-reduce:transition-none"
                style="width: {Math.min((task.step ?? 0) / (task.total ?? 1), 1) * 100}%"
              ></div>
            {:else}
              <div class="indeterminate h-full rounded-full bg-accent"></div>
            {/if}
          </div>

          <!-- Feste Höhe, damit die Anzeige bei leerer Zeile nicht springt. -->
          <p class="mt-1 h-4 truncate font-mono text-xs text-gray-600 dark:text-gray-400">
            {task.line}
          </p>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .indeterminate {
    width: 35%;
    animation: slide 1.4s ease-in-out infinite;
  }

  @keyframes slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(286%);
    }
  }

  /* Ohne Bewegung: ruhender, abgeschwächter Balken über die volle Breite. */
  @media (prefers-reduced-motion: reduce) {
    .indeterminate {
      width: 100%;
      opacity: 0.4;
      animation: none;
    }
  }
</style>
