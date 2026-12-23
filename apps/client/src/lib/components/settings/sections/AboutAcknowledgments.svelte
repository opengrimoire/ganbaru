<!--
  @component
  The Acknowledgments part of Settings > About: one row per kind of borrowed work and one for the scholarship
  behind the app's creator, whose buttons open their credits.
-->
<script lang="ts">
  import Eye from "@lucide/svelte/icons/eye";
  import AboutInformation from "$lib/components/vault/AboutInformation.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { SCHOLARSHIP_NAME, type AboutInformationKind } from "$lib/vault/about-information";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "../action-buttons";
  import SettingsActionRow from "../SettingsActionRow.svelte";
  import AboutLink from "./AboutLink.svelte";

  const FREESOUND_URL = "https://freesound.org/";
  const { t } = getLocalization();

  type CreditsKind = Extract<AboutInformationKind, "rust" | "npm" | "sounds" | "icons" | "third-party" | "scholarship">;

  let openCredits = $state<CreditsKind | null>(null);
</script>

{#snippet creditsButton(kind: CreditsKind, label: string)}
  <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={() => { openCredits = kind; }}>
    <Eye size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    <span>{label}</span>
  </button>
{/snippet}

<section class="flex flex-col gap-4">
  <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.acknowledgmentsHeading")}</h2>
  <div class="flex flex-col gap-3">
    <SettingsActionRow label={t("settings.about.rustDependencies")} description={t("settings.about.rustDependenciesDescription")}>
      {#snippet actions()}{@render creditsButton("rust", t("settings.about.seeAttribution"))}{/snippet}
    </SettingsActionRow>
    <SettingsActionRow label={t("settings.about.npmDependencies")} description={t("settings.about.npmDependenciesDescription")}>
      {#snippet actions()}{@render creditsButton("npm", t("settings.about.seeAttribution"))}{/snippet}
    </SettingsActionRow>
    <SettingsActionRow label={t("settings.about.thirdPartyLicenses")} description={t("settings.about.thirdPartyLicensesDescription")}>
      {#snippet actions()}{@render creditsButton("third-party", t("settings.about.seeLicenses"))}{/snippet}
    </SettingsActionRow>
    <SettingsActionRow label={t("settings.about.soundEffects")}>
      {#snippet description()}
        {t("settings.about.soundEffectsDescriptionPrefix")}
        <AboutLink url={FREESOUND_URL} label="Freesound" />
      {/snippet}
      {#snippet actions()}{@render creditsButton("sounds", t("settings.about.seeAttribution"))}{/snippet}
    </SettingsActionRow>
    <SettingsActionRow label={t("settings.about.icons")} description={t("settings.about.iconsDescription")}>
      {#snippet actions()}{@render creditsButton("icons", t("settings.about.seeAttribution"))}{/snippet}
    </SettingsActionRow>
    <SettingsActionRow label={SCHOLARSHIP_NAME} description={t("settings.about.scholarship.description")}>
      {#snippet actions()}{@render creditsButton("scholarship", t("settings.about.scholarship.seeDonors"))}{/snippet}
    </SettingsActionRow>
  </div>
</section>

{#if openCredits}
  <AboutInformation kind={openCredits} onClose={() => { openCredits = null; }} />
{/if}
