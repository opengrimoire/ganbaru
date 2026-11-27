<script lang="ts">
  import type { ShareSummary } from "$lib/api/collaboration";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatList, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { isRetryableCollaborationError } from "$lib/api/collaboration";
  import { formatAssetBytes, summaryItems } from "./share-summary";
  import type { ChildMembership, FoundingChoice, SummaryRead } from "./sharing-flow";

  /**
   * What a private item shows above the invite field: one line saying what sharing it includes, and, for an item inside
   * a shared parent, who can open it once shared. Like Google Docs' general access row, the choice sits in one quiet
   * picker, and its fixed nature is said once in the picker's description. A project also says what stays private and
   * lists the items inside it that were shared on their own, with what sharing the project does to each.
   */
  let {
    summary,
    project,
    choice,
    membership,
    disabled,
    onChooseMembership,
    onRetrySummary,
  }: {
    summary: SummaryRead;
    project: boolean;
    choice: FoundingChoice;
    membership: ChildMembership;
    disabled: boolean;
    onChooseMembership: (membership: ChildMembership) => void;
    onRetrySummary: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  const parentTitle = $derived(choice.kind === "none" ? null : choice.parentTitle);
  const inheritLabel = $derived(parentTitle === null ? t("collaboration.share.generalAccess.inherit") : t("collaboration.share.generalAccess.inheritNamed", parentTitle));
  const options = $derived([
    { value: "inherit", label: inheritLabel },
    { value: "restricted", label: t("collaboration.share.generalAccess.restricted") },
  ]);

  function summaryLine(loaded: ShareSummary): string {
    const size = formatAssetBytes(localization.locale, loaded.assetBytes);
    const parts = summaryItems(loaded).map((item) => {
      if (item.kind === "files" && size !== null) return t("collaboration.share.summary.filesSize", size);
      return t(`collaboration.share.summary.${item.kind}`, item.count, formatNumber(localization.locale, item.count));
    });
    if (loaded.capped) {
      if (parts.length === 0) return t("collaboration.share.summary.uncounted");
      return t("collaboration.share.summary.lineAtLeast", formatList(localization.locale, parts));
    }
    if (parts.length === 0) return t("collaboration.share.summary.empty");
    return t("collaboration.share.summary.line", formatList(localization.locale, parts));
  }
</script>

<div class="flex flex-col gap-2">
  {#if summary.status === "loading"}
    <Loading layout="inline" label={t("collaboration.share.summary.loading")} showLabel />
  {:else if summary.status === "failed"}
    <Notice
      message={t(`collaboration.share.error.${summary.error.code}`)}
      onRetry={isRetryableCollaborationError(summary.error.code) ? onRetrySummary : undefined}
      retryLabel={t("collaboration.share.retry")}
      copy={false}
    />
  {:else if summary.status === "loaded"}
    <p class="text-panel-detail text-muted-foreground">{summaryLine(summary.summary)}</p>
    {#if summary.summary.outsideLinks > 0}
      <p class="text-panel-detail text-muted-foreground">
        {t("collaboration.share.summary.outsideLinks", summary.summary.outsideLinks, formatNumber(localization.locale, summary.summary.outsideLinks))}
      </p>
    {/if}
    {#if project}
      <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.summary.notShared")}</p>
    {/if}
    {#if summary.summary.earlierShares.length > 0}
      <div class="flex flex-col gap-1">
        <h3 class="menu-label -mx-2">{t("collaboration.share.summary.earlierHeading")}</h3>
        <ul class="flex flex-col gap-1">
          {#each summary.summary.earlierShares as earlier (`${earlier.kind}:${earlier.rootKey}`)}
            <li class="flex min-w-0 flex-col">
              <span class="truncate text-panel-detail">{earlier.title}</span>
              <span class="text-panel-detail text-muted-foreground">{t(`collaboration.share.summary.earlier.${earlier.effect}`)}</span>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  {/if}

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
  {:else if choice.kind === "blocked"}
    <p class="text-panel-detail text-muted-foreground">{parentTitle === null ? t("collaboration.share.generalAccess.blocked") : t("collaboration.share.generalAccess.blockedNamed", parentTitle)}</p>
  {/if}
</div>
