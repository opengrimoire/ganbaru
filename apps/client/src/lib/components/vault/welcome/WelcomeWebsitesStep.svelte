<script lang="ts">
  import DistractionsBlockedCategories from "$lib/components/settings/distractions/DistractionsBlockedCategories.svelte";
  import DistractionsWebsiteList from "$lib/components/settings/distractions/DistractionsWebsiteList.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { distractionsEditProblemMessageKey } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS } from "$lib/vault/welcome-layout";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen that picks the websites to block, with the same controls as the browser settings: the categories,
   * then the person's own websites next to the exceptions. Every change saves as it is made.
   */
  const { t } = getLocalization();
  const distractions = getDistractions();
</script>

<section class="relative flex h-full flex-col">
  <div use:scrollEdgeFadeAction={{ edges: "bottom" }} class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
    <div class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-6 pb-4 @min-[860px]:gap-10 @min-[860px]:pb-6")}>
      <WelcomeStepHeader headline={t("vaultSetup.websites.headline")} />

      <div class="flex min-w-0 flex-col gap-6">
        {#if distractions.editProblem}
          <Notice message={t(distractionsEditProblemMessageKey(distractions.editProblem))} />
        {/if}
        <DistractionsBlockedCategories />
        <div class="grid min-w-0 gap-6 @min-[760px]:grid-cols-2 @min-[760px]:gap-12">
          <DistractionsWebsiteList list="blocked" />
          <DistractionsWebsiteList list="exception" />
        </div>
      </div>
    </div>
  </div>
</section>
