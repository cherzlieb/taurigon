<script>
  import "../app.css";
  import { onMount } from "svelte";
  import { theme } from "#lib/stores/theme";
  import { accent } from "#lib/stores/accent";
  import Sidebar from "#lib/components/Sidebar.svelte";
  import ConfirmDialog from "#lib/components/ConfirmDialog.svelte";
  import Toaster from "#lib/components/Toaster.svelte";

  onMount(() => {
    theme.init();
    accent.init();
  });
</script>

<div class="flex h-screen overflow-hidden">
  <Sidebar />
  <!-- `relative`: absolut positionierte Elemente (z. B. `sr-only`) bleiben im
       Scrollbereich und verlängern nicht das Dokument. -->
  <div class="relative min-w-0 flex-1 overflow-y-auto">
    <slot />
  </div>
</div>

<!-- Globaler Bestätigungsdialog (gesteuert über stores/dialog.js) -->
<ConfirmDialog />

<!-- Globale Toast-Meldungen (gesteuert über stores/toast.js) -->
<Toaster />
