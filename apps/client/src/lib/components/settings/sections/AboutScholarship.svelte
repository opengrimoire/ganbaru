<!--
  @component
  Thanks for the Líderes del Mañana scholarship: what it is, then the donors its public wall names, by first letter.
-->
<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    groupDonorsByLetter,
    SCHOLARSHIP_DONOR_WALL_URL,
    SCHOLARSHIP_DONORS,
  } from "$lib/vault/scholarship-donors";
  import AboutLink from "./AboutLink.svelte";

  const { t } = getLocalization();
  const donorGroups = groupDonorsByLetter(SCHOLARSHIP_DONORS);
</script>

<div class="@container flex min-w-0 flex-col gap-4 px-1 text-[0.866667rem] leading-6 text-foreground">
  <div class="flex flex-col gap-3">
    <p>{t("settings.about.scholarship.story")}</p>
    <p>{t("settings.about.scholarship.thanks")}</p>
    <p class="text-muted-foreground">
      {t("settings.about.scholarship.namesSource")}
      <AboutLink url={SCHOLARSHIP_DONOR_WALL_URL} label={t("settings.about.scholarship.donorWall")} />
    </p>
  </div>
  <div class="flex flex-col gap-4" lang="es" data-selectable-content>
    {#each donorGroups as group (group.letter)}
      <section class="flex flex-col gap-1">
        <h4 class="font-semibold text-muted-foreground">{group.letter}</h4>
        <ul class="gap-x-6 @md:columns-2">
          {#each group.donors as donor (donor)}
            <li class="break-inside-avoid py-0.5 leading-5 wrap-anywhere">{donor}</li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
  <p class="font-semibold">{t("settings.about.scholarship.anonymousDonors")}</p>
</div>
