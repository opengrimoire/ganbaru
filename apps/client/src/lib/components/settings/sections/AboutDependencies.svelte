<!--
  @component
  The credits of the open source packages Ganbaru depends on directly, one Settings row each: the package, its authors,
  its license, and its registry page, with a search.
-->
<script lang="ts">
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    dependencyPageUrl,
    filterDependencyCredits,
    type DependencyCredit,
    type DependencyRegistry,
  } from "$lib/vault/dependency-credits";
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
  let query = $state("");
  const credits = $derived(filterDependencyCredits(CREDITS[registry], query));
</script>

<!-- As tall as the scroll area, so a search with few results does not move the page. -->
<div class="flex min-h-[100cqh] min-w-0 flex-col gap-3">
  <div class="flex px-1 text-[0.866667rem] leading-6">
    <SearchField
      inline
      focusOnMount={false}
      bind:value={query}
      label={t("settings.about.searchDependencies")}
      clearLabel={t("settings.about.clearDependencySearch")}
    />
  </div>
  {#each credits as credit (credit.name)}
    {@const pageUrl = dependencyPageUrl(registry, credit.name)}
    {#snippet description()}
      <div>{t("settings.about.dependencyAuthors", formatList(localization.locale, credit.authors))}</div>
      <div>{t("settings.about.licenseHeading")}: {credit.license}</div>
      <div><AboutLink url={pageUrl} label={pageUrl.replace(/^https:\/\/(?:www\.)?/u, "")} /></div>
    {/snippet}
    <SettingsActionRow label={credit.name} {description} />
  {:else}
    <p class="px-1 text-[0.866667rem] text-muted-foreground">{t("settings.about.noDependenciesFound")}</p>
  {/each}
</div>
