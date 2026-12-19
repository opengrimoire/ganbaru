<script lang="ts">
  import type { Snippet } from "svelte";
  import Eye from "@lucide/svelte/icons/eye";
  import AboutAcknowledgments from "./AboutAcknowledgments.svelte";
  import AboutInformationDialog from "$lib/components/vault/AboutInformationDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  const actionButtonClass =
    "inline-flex h-(--control-height) shrink-0 items-center justify-center gap-1.5 rounded-md border border-border bg-card px-2.5 text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent focus:outline-none focus-visible:ring-1 focus-visible:ring-ring dark:bg-transparent";
  /** Settings > About: license, build and updates, and acknowledgments. */
  let { build }: {
    /** The platform's Build section, shown after License. */
    build?: Snippet;
  } = $props();

  const { t } = getLocalization();

  let licenseOpen = $state(false);
</script>

<div class="flex flex-col gap-6">
  <section class="flex flex-col gap-4">
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.licenseHeading")}</h2>

    <div class="flex flex-col gap-3">
      <div class="flex items-start justify-between gap-4 px-1 py-1 max-[480px]:flex-col max-[480px]:items-stretch max-[480px]:gap-2">
        <div class="min-w-0 flex-1">
          <div class="text-[0.866667rem] text-foreground">{t("settings.about.licenseName")}</div>
          <div class="mt-0.5 text-[0.8rem] leading-5 text-muted-foreground">
            {t("settings.about.licenseDescription")}
          </div>
        </div>
        <button
          type="button"
          class={actionButtonClass}
          onclick={() => {
            licenseOpen = true;
          }}
        >
          <Eye size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
          <span>{t("settings.about.readFullLicense")}</span>
        </button>
      </div>

      <div class="px-1 py-1">
        <div class="text-[0.866667rem] text-foreground">{t("settings.about.summaryHeading")}</div>
        <div class="mt-0.5 text-[0.8rem] leading-5 text-muted-foreground">
          {t("settings.about.summaryLead")} {t("settings.about.summaryDetails")}
        </div>
      </div>
    </div>
  </section>

  {#if build}
    <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>

    {@render build()}
  {/if}

  <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>

  <AboutAcknowledgments />
</div>

{#if licenseOpen}
  <AboutInformationDialog kind="license" onClose={() => { licenseOpen = false; }} />
{/if}
