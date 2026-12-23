<!--
  @component
  The open source software in Ganbaru from one source, one row each, with a search. The packages that Ganbaru depends on
  directly come first, with their authors and registry page. The other shipped software follows with its license.
-->
<script lang="ts">
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { dependencyPageUrl, filterDependencyCredits, type DependencyCredit } from "$lib/vault/dependency-credits";
  import { NPM_DEPENDENCY_CREDITS, RUST_DEPENDENCY_CREDITS } from "$lib/vault/dependency-credits.generated";
  import { filterShippedSoftware, type ShippedSoftware, type SoftwareSource } from "$lib/vault/third-party-notices";
  import AboutLink from "./AboutLink.svelte";
  import AboutSoftwareRow from "./AboutSoftwareRow.svelte";

  const CREDITS: Record<SoftwareSource, readonly DependencyCredit[]> = {
    rust: RUST_DEPENDENCY_CREDITS,
    npm: NPM_DEPENDENCY_CREDITS,
    other: [],
  };

  let {
    source,
    shipped = [],
  }: {
    source: SoftwareSource;
    /** The software of this source that ships, with its license texts. Without it, only the direct packages show. */
    shipped?: readonly ShippedSoftware[];
  } = $props();
  const localization = getLocalization();
  const { t } = localization;
  let query = $state("");
  const textsByName = $derived(new Map(shipped.map(({ name, texts }) => [name, texts])));
  const indirect = $derived.by(() => {
    const direct = new Set(CREDITS[source].map(({ name }) => name));
    return shipped.filter(({ name }) => !direct.has(name));
  });
  const credits = $derived(filterDependencyCredits(CREDITS[source], query));
  const others = $derived(filterShippedSoftware(indirect, query));
</script>

{#snippet licenseLine(license: string)}
  <div>{t("settings.about.licenseHeading")}: {license}</div>
{/snippet}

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
    <AboutSoftwareRow name={credit.name} texts={textsByName.get(credit.name)}>
      {#if source !== "other"}
        {@const pageUrl = dependencyPageUrl(source, credit.name)}
        <div>{t("settings.about.dependencyAuthors", formatList(localization.locale, credit.authors))}</div>
        {@render licenseLine(credit.license)}
        <div class="relative z-10 w-fit"><AboutLink url={pageUrl} label={pageUrl.replace(/^https:\/\/(?:www\.)?/u, "")} /></div>
      {/if}
    </AboutSoftwareRow>
  {/each}
  {#if others.length > 0 && source !== "other"}
    <h3 class="px-1 pt-3 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.indirectDependencies")}</h3>
  {/if}
  {#each others as software (software.name)}
    <AboutSoftwareRow name={software.name} texts={software.texts}>{@render licenseLine(software.license)}</AboutSoftwareRow>
  {/each}
  {#if credits.length === 0 && others.length === 0}
    <p class="px-1 text-[0.866667rem] text-muted-foreground">{t("settings.about.noDependenciesFound")}</p>
  {/if}
</div>
