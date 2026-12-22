<script lang="ts">
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ChildMembership, FoundingChoice } from "./sharing-flow";

  /**
   * Who can open a private item inside a shared parent once it is shared. Like Google Docs' general access row, the
   * choice sits in one quiet picker, and its fixed nature is said once in the picker's description.
   */
  let {
    choice,
    membership,
    disabled,
    onChooseMembership,
  }: {
    choice: Exclude<FoundingChoice, { kind: "none" }>;
    membership: ChildMembership;
    disabled: boolean;
    onChooseMembership: (membership: ChildMembership) => void;
  } = $props();

  const { t } = getLocalization();

  const parentTitle = $derived(choice.parentTitle);
  const inheritLabel = $derived(parentTitle === null ? t("collaboration.share.generalAccess.inherit") : t("collaboration.share.generalAccess.inheritNamed", parentTitle));
  const options = $derived([
    { value: "inherit", label: inheritLabel },
    { value: "restricted", label: t("collaboration.share.generalAccess.restricted") },
  ]);
</script>

{#if choice.kind === "choose"}
  <div class="flex flex-col gap-1">
    <h3 class="menu-label -mx-2">{t("collaboration.share.generalAccess.heading")}</h3>
    <Select
      value={membership}
      {options}
      ariaLabel={t("collaboration.share.generalAccess.label")}
      description={t("collaboration.share.generalAccess.fixed")}
      inline
      appearance="quiet"
      showSelectedSummary={false}
      {disabled}
      class="w-auto self-start"
      onChange={(value) => onChooseMembership(value === "restricted" ? "restricted" : "inherit")}
    />
  </div>
{:else if choice.kind === "closed"}
  <p class="text-panel-detail text-muted-foreground">{parentTitle === null ? t("collaboration.share.generalAccess.closed") : t("collaboration.share.generalAccess.closedNamed", parentTitle)}</p>
{:else}
  <p class="text-panel-detail text-muted-foreground">{parentTitle === null ? t("collaboration.share.generalAccess.blocked") : t("collaboration.share.generalAccess.blockedNamed", parentTitle)}</p>
{/if}
