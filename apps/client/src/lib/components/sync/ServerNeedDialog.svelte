<script lang="ts">
  import StepsDialog from "$lib/components/ui/StepsDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** Answers whether a vault needs a server, by where its devices are and when they are on. */
  let { onClose }: { onClose: () => void } = $props();

  const CASES = ["sameNetwork", "apart", "rarelyTogether"] as const;
  const { t } = getLocalization();
</script>

<StepsDialog title={t("sync.serverNeed.title")} layer="second" {onClose}>
  <dl class="flex flex-col divide-y divide-border">
    {#each CASES as id (id)}
      <div class="flex flex-col gap-0.5 py-3 first:pt-0 last:pb-0">
        <dt class="text-sm leading-5 font-medium text-foreground">{t(`sync.serverNeed.${id}.when`)}</dt>
        <dd class="text-[0.8rem] leading-5 text-muted-foreground">{t(`sync.serverNeed.${id}.answer`)}</dd>
      </div>
    {/each}
  </dl>
</StepsDialog>
