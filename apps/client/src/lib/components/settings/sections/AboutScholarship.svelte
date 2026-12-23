<!--
  @component
  Thanks for the Líderes del Mañana scholarship: what it is and how to donate, then the donors its public wall names, by
  first letter and with a search.
-->
<script lang="ts">
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { SCHOLARSHIP_NAME } from "$lib/vault/about-information";
  import {
    filterDonors,
    groupDonorsByLetter,
    SCHOLARSHIP_DONATE_URL,
    SCHOLARSHIP_DONOR_WALL_URL,
    SCHOLARSHIP_DONORS,
    SCHOLARSHIP_URL,
    UNIVERSITY_RANKING_URL,
  } from "$lib/vault/scholarship-donors";
  import AboutLink from "./AboutLink.svelte";

  const { t } = getLocalization();
  let query = $state("");
  const donorGroups = $derived(groupDonorsByLetter(filterDonors(SCHOLARSHIP_DONORS, query)));
</script>

<div class="@container flex min-w-0 flex-col gap-4 px-1 text-[0.866667rem] leading-6 text-foreground">
  <div class="flex flex-col gap-3">
    <p>
      {t("settings.about.scholarship.storyLead")}
      <AboutLink url={SCHOLARSHIP_URL} label={SCHOLARSHIP_NAME} />
      {t("settings.about.scholarship.storyUniversity")}
      (<AboutLink url={UNIVERSITY_RANKING_URL} label={t("settings.about.scholarship.ranking")} />).
    </p>
    <p>{t("settings.about.scholarship.program")}</p>
    <p>{t("settings.about.scholarship.support")}</p>
    <p>{t("settings.about.scholarship.education")}</p>
    <p>
      {t("settings.about.scholarship.thanks")}
      {t("settings.about.scholarship.donateLead")}
      <AboutLink url={SCHOLARSHIP_DONATE_URL} label={t("settings.about.scholarship.donate")} />.
    </p>
    <p>
      {t("settings.about.scholarship.donorWallLead")}
      <AboutLink url={SCHOLARSHIP_DONOR_WALL_URL} label={t("settings.about.scholarship.donorWall")} />{t("settings.about.scholarship.donorWallThanks")}
    </p>
  </div>
  <div class="flex">
    <SearchField
      inline
      focusOnMount={false}
      bind:value={query}
      label={t("settings.about.scholarship.searchDonors")}
      clearLabel={t("settings.about.scholarship.clearSearch")}
    />
  </div>
  <div class="flex flex-col gap-4" data-selectable-content>
    {#each donorGroups as group (group.letter)}
      <section class="flex flex-col gap-1">
        <h4 class="font-semibold text-muted-foreground">{group.letter}</h4>
        <ul class="gap-x-6 @md:columns-2" lang="es">
          {#each group.donors as donor (donor)}
            <li class="break-inside-avoid py-0.5 leading-5 wrap-anywhere">{donor}</li>
          {/each}
        </ul>
      </section>
    {:else}
      <p class="text-muted-foreground">{t("settings.about.scholarship.noDonorsFound")}</p>
    {/each}
  </div>
</div>
