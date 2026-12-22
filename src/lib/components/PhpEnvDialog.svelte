<script>
  import { onMount } from "svelte";
  import { RotateCw, X } from "@lucide/svelte";
  import {
    phpTools,
    phpEnvSaving,
    loadPhpTools,
    savePhpEnv,
  } from "#lib/stores/phpEnv";
  import { toast } from "#lib/stores/toast";

  /** @type {import("#lib/stores/projects").Project} */
  export let project;
  /** @type {() => void} */
  export let onClose;

  /** @type {Record<string, boolean>} */
  let checked = Object.fromEntries((project.tools ?? []).map((t) => [t, true]));
  let extra = project.containerfile_extra ?? "";
  /** @type {string | null} */
  let error = null;
  /** @type {HTMLDivElement} */
  let panel;
  /** Wird false, sobald der Dialog weg ist (z. B. Seitenwechsel). */
  let mounted = true;

  $: saving = !!$phpEnvSaving[project.name];

  onMount(() => {
    const trigger = document.activeElement;
    loadPhpTools();
    panel.focus();
    return () => {
      mounted = false;
      if (trigger instanceof HTMLElement && trigger.isConnected) trigger.focus();
    };
  });

  async function save() {
    error = null;
    const tools = $phpTools.filter((t) => checked[t.id]).map((t) => t.id);
    const result = await savePhpEnv(project.name, tools, extra);
    if (result === null) {
      if (mounted) onClose();
    } else if (mounted) {
      error = result;
    } else {
      toast.error(result);
    }
  }

  /** @param {KeyboardEvent} event */
  function handleKeydown(event) {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
      return;
    }
    // Der Fokus bleibt im Dialog.
    if (event.key !== "Tab") return;
    const items = /** @type {HTMLElement[]} */ (
      Array.from(
        panel.querySelectorAll(
          "button:not([disabled]), input:not([disabled]), textarea:not([disabled])",
        ),
      )
    );
    if (items.length === 0) return;
    const first = items[0];
    const last = items[items.length - 1];
    const active = document.activeElement;
    if (event.shiftKey && (active === first || active === panel)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && active === last) {
      event.preventDefault();
      first.focus();
    }
  }
</script>

<svelte:window on:keydown={handleKeydown} />

<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
  <div
    bind:this={panel}
    tabindex="-1"
    class="max-h-full w-full max-w-xl overflow-y-auto rounded-xl border
           border-gray-200 bg-white p-5 shadow-xl outline-hidden
           dark:border-gray-800 dark:bg-gray-900"
    role="dialog"
    aria-modal="true"
    aria-labelledby="php-env-title"
  >
    <div class="flex items-start justify-between gap-3">
      <div>
        <h3 id="php-env-title" class="font-semibold">
          PHP-Umgebung von {project.name}
        </h3>
        <p class="text-sm text-gray-500">
          PHP {project.php_version} – gilt nur für dieses Projekt
        </p>
      </div>
      <button
        type="button"
        class="rounded-sm p-1 text-gray-400 hover:bg-gray-100 dark:hover:bg-gray-800"
        on:click={onClose}
        aria-label="Schließen"
      >
        <X size={16} />
      </button>
    </div>

    <form on:submit|preventDefault={save}>
      <fieldset class="mt-4 space-y-2" disabled={saving}>
        <legend class="mb-2 text-xs font-medium text-gray-500">Tools</legend>
        {#each $phpTools as tool (tool.id)}
          <label class="flex cursor-pointer items-start gap-3 text-sm">
            <input
              type="checkbox"
              class="mt-0.5 h-4 w-4 shrink-0 accent-accent-600"
              bind:checked={checked[tool.id]}
            />
            <span>
              <span class="font-medium">{tool.label}</span>
              <span class="block text-xs text-gray-500">{tool.description}</span>
            </span>
          </label>
        {/each}
      </fieldset>

      <label class="mt-4 block text-xs font-medium text-gray-500" for="php-env-extra">
        Eigene Containerfile-Zeilen (optional)
      </label>
      <textarea
        id="php-env-extra"
        bind:value={extra}
        disabled={saving}
        rows="5"
        maxlength="4000"
        spellcheck="false"
        placeholder="RUN apk add --no-cache imagemagick"
        class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2
               font-mono text-xs outline-hidden focus:border-accent-500
               disabled:opacity-60 dark:border-gray-700 dark:bg-gray-800"
      ></textarea>
      <p class="text-xs text-gray-500">
        Werden beim Bauen nach den Tools ausgeführt. Ohne <code>FROM</code>.
      </p>

      {#if error}
        <pre
          class="mt-3 max-h-48 overflow-auto rounded-lg bg-status-stopped/10 p-3
                 text-xs break-words whitespace-pre-wrap text-status-stopped"
          role="alert">{error}</pre>
      {/if}

      <div class="mt-5 flex items-center justify-end gap-2">
        {#if saving}
          <p class="mr-auto text-xs text-gray-500" role="status">
            Das Bauen kann einige Minuten dauern. Du kannst den Dialog schließen.
          </p>
        {/if}
        <button
          type="button"
          class="rounded-lg bg-gray-200 px-4 py-2 text-sm font-medium transition
                 hover:bg-gray-300 dark:bg-gray-800 dark:hover:bg-gray-700"
          on:click={onClose}
        >
          {saving ? "Schließen" : "Abbrechen"}
        </button>
        <button
          type="submit"
          class="flex items-center gap-2 rounded-lg bg-accent-600 px-4 py-2
                 text-sm font-medium text-white transition hover:bg-accent-500
                 disabled:opacity-50"
          disabled={saving || $phpTools.length === 0}
        >
          {#if saving}
            <RotateCw size={15} class="animate-spin" /> Wird gebaut …
          {:else}
            Speichern &amp; neu bauen
          {/if}
        </button>
      </div>
    </form>
  </div>
</div>
