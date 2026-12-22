<!--
  @component
  The Acknowledgments part of Settings > About: one row per kind of borrowed work, whose button opens its credits.
-->
<script lang="ts">
  import Eye from "@lucide/svelte/icons/eye";
  import AboutInformationDialog from "$lib/components/vault/AboutInformationDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "../action-buttons";
  import SettingsActionRow from "../SettingsActionRow.svelte";
  import AboutLink from "./AboutLink.svelte";

  const FREESOUND_URL = "https://freesound.org/";
  const { t } = getLocalization();

  let openCredits = $state<"sounds" | "icons" | null>(null);
</script>

{#snippet creditsButton(kind: "sounds" | "icons")}
  <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={() => { openCredits = kind; }}>
    <Eye size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    <span>{t("settings.about.seeAttribution")}</span>
  </button>
{/snippet}

<section class="flex flex-col gap-4">
  <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.acknowledgmentsHeading")}</h2>
  <div class="flex flex-col gap-3">
    <SettingsActionRow label={t("settings.about.soundEffects")}>
      {#snippet description()}
        {t("settings.about.soundEffectsDescriptionPrefix")}
        <AboutLink url={FREESOUND_URL} label="Freesound" />
      {/snippet}
      {#snippet actions()}{@render creditsButton("sounds")}{/snippet}
    </SettingsActionRow>
    <SettingsActionRow label={t("settings.about.icons")} description={t("settings.about.iconsDescription")}>
      {#snippet actions()}{@render creditsButton("icons")}{/snippet}
    </SettingsActionRow>
  </div>
</section>

{#if openCredits}
  <AboutInformationDialog kind={openCredits} onClose={() => { openCredits = null; }} />
{/if}
