<!--
  @component
  A warning mark beside the Recovery kit label while the kit is not saved yet, explained by its tooltip.
-->
<script lang="ts">
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  const { t } = getLocalization();
  const label = $derived(t("sync.kit.unsaved"));
</script>

<span class="inline-flex shrink-0 text-muted-foreground" role="img" aria-label={label} data-app-tooltip={label}>
  <CircleAlert size={14} strokeWidth={1.8} aria-hidden="true" />
</span>
