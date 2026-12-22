<script>
  import CopyButton from "#lib/components/CopyButton.svelte";

  /** Angezeigter und kopierbarer Wert (Befehl, Pfad, Fingerabdruck). */
  export let value;
  /** Beschriftung für Tooltip und Screenreader des Kopier-Buttons. */
  export let label = "Wert";
</script>

<!-- Nie abschneiden: lange Werte brechen um. -->
<div class="flex min-w-0 items-start gap-1">
  <code
    class="min-w-0 wrap-anywhere rounded-sm bg-gray-100 px-1.5 py-0.5 text-xs
           text-gray-700 dark:bg-gray-800 dark:text-gray-300"
  >{value}</code>
  <CopyButton {value} {label} size={12} />
</div>
