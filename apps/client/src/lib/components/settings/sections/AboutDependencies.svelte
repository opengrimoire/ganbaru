<!--
  @component
  The credits of the open source packages Ganbaru depends on directly, one Settings row each: the package, its authors,
  its license, and its registry page.
-->
<script lang="ts">
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { dependencyPageUrl, type DependencyCredit, type DependencyRegistry } from "$lib/vault/dependency-credits";
  import { NPM_DEPENDENCY_CREDITS, RUST_DEPENDENCY_CREDITS } from "$lib/vault/dependency-credits.generated";
  import SettingsActionRow from "../SettingsActionRow.svelte";
  import AboutLink from "./AboutLink.svelte";

  const CREDITS: Record<DependencyRegistry, readonly DependencyCredit[]> = {
    rust: RUST_DEPENDENCY_CREDITS,
    npm: NPM_DEPENDENCY_CREDITS,
  };

  let { registry }: { registry: DependencyRegistry } = $props();
  const localization = getLocalization();
  const { t } = localization;
</script>

<div class="flex min-w-0 flex-col gap-3">
  {#each CREDITS[registry] as credit (credit.name)}
    {@const pageUrl = dependencyPageUrl(registry, credit.name)}
    {#snippet description()}
      <div>{t("settings.about.dependencyAuthors", formatList(localization.locale, credit.authors))}</div>
      <div>{t("settings.about.licenseHeading")}: {credit.license}</div>
      <div><AboutLink url={pageUrl} label={pageUrl.replace(/^https:\/\/(?:www\.)?/u, "")} /></div>
    {/snippet}
    <SettingsActionRow label={credit.name} {description} />
  {/each}
</div>
