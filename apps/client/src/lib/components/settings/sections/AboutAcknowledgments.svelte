<!--
  @component
  The Acknowledgments part of Settings > About, whose rows open their credits.
-->
<script lang="ts">
  import AboutInformation from "$lib/components/vault/AboutInformation.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { CreditsKind } from "$lib/vault/about-information";
  import AboutAcknowledgmentRows from "./AboutAcknowledgmentRows.svelte";

  const { t } = getLocalization();
  let openCredits = $state<CreditsKind | null>(null);
</script>

<section class="flex flex-col gap-4">
  <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.acknowledgmentsHeading")}</h2>
  <AboutAcknowledgmentRows onOpen={(kind) => { openCredits = kind; }} />
</section>

{#if openCredits}
  <AboutInformation kind={openCredits} onClose={() => { openCredits = null; }} />
{/if}
