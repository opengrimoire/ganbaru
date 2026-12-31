<!--
  @component
  One row per kind of borrowed work and one for the scholarship behind the app's creator. Their buttons ask the owner to
  open the credits, so a dialog can place the credits above itself.
-->
<script lang="ts">
  import Eye from "@lucide/svelte/icons/eye";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { SCHOLARSHIP_NAME, type CreditsKind } from "$lib/vault/about-information";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "../action-buttons";
  import SettingsActionRow from "../SettingsActionRow.svelte";
  import AboutLink from "./AboutLink.svelte";

  const FREESOUND_URL = "https://freesound.org/";
  let { onOpen }: { onOpen: (kind: CreditsKind) => void } = $props();
  const { t } = getLocalization();
</script>

{#snippet creditsButton(kind: CreditsKind, label: string)}
  <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} onclick={() => onOpen(kind)}>
    <Eye size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    <span>{label}</span>
  </button>
{/snippet}

<div class="flex flex-col gap-3">
  <SettingsActionRow label={t("settings.about.rustDependencies")} description={t("settings.about.rustDependenciesDescription")}>
    {#snippet actions()}{@render creditsButton("rust", t("settings.about.seeAttribution"))}{/snippet}
  </SettingsActionRow>
  <SettingsActionRow label={t("settings.about.npmDependencies")} description={t("settings.about.npmDependenciesDescription")}>
    {#snippet actions()}{@render creditsButton("npm", t("settings.about.seeAttribution"))}{/snippet}
  </SettingsActionRow>
  <SettingsActionRow label={t("settings.about.otherSoftware")} description={t("settings.about.otherSoftwareDescription")}>
    {#snippet actions()}{@render creditsButton("other", t("settings.about.seeAttribution"))}{/snippet}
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
