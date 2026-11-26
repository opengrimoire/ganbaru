<script lang="ts">
  import { untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Share2 from "@lucide/svelte/icons/share-2";
  import X from "@lucide/svelte/icons/x";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import { floatPanel } from "$lib/components/contacts/float-panel";
  import ProjectPickerMobileDialog from "$lib/components/projects/pickers/ProjectPickerMobileDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getSharing } from "$lib/stores/sharing.svelte";
  import { cn } from "$lib/utils";
  import { buildAccessView, listedPersonKeys } from "./access-list";
  import ConnectivityLine from "$lib/components/invitations/ConnectivityLine.svelte";
  import ShareCodePanel from "$lib/components/invitations/ShareCodePanel.svelte";
  import ShareAccessRow from "./ShareAccessRow.svelte";
  import ShareInvitePanel from "./ShareInvitePanel.svelte";
  import { formatAssetBytes, summaryIsEmpty, summaryItems } from "./share-summary";
  import type { ShareRequest, ShareTarget } from "./sharing-flow";

  /**
   * The one Share dialog, for every scope kind: who has access, how to invite someone, and how far the share reaches.
   * It opens the scope in the sharing store while mounted and closes it when unmounted. Desktop anchors it to the
   * Share button; the mobile shell shows the same content as a sheet.
   */
  let {
    anchor = null,
    target,
    mobileLayout = false,
    onClose,
  }: {
    anchor?: HTMLElement | null;
    target: ShareTarget;
    mobileLayout?: boolean;
    onClose: () => void;
  } = $props();

  const GENERAL_INHERIT = "inherit";
  const GENERAL_RESTRICTED = "restricted";
  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const sharing = getSharing();

  let confirmingStop = $state(false);

  const kind = $derived(target.scope.kind);
  const rootKey = $derived(target.scope.rootKey);
  const title = $derived(target.title);
  const flow = $derived(sharing.state);
  const access = $derived(sharing.access);
  const view = $derived(access === null ? null : buildAccessView(access));
  const failure = $derived(flow.phase === "failed" ? flow.error : null);
  const failureText = $derived(failure === null ? null : t(`collaboration.share.error.${failure.code}`));
  const retryLabel = $derived(t("collaboration.share.retry"));
  const localName = $derived(preferences.profileDisplayName.trim() || t("collaboration.share.you"));
  const summary = $derived(sharing.summary);
  const notice = $derived(sharing.notice);
  const noticeName = $derived.by(() => {
    if (notice === null || view === null) return null;
    const row = view.rows.find((candidate) => candidate.personKey === notice.personKey);
    return row?.name ?? t("collaboration.share.unknownPerson");
  });
  const canDismiss = $derived(access !== null && (access.sharing === "shared" || summary !== null));
  const choice = $derived(sharing.choice);
  const membership = $derived(sharing.membership);
  const parentTitle = $derived(choice !== null && "parentTitle" in choice ? choice.parentTitle : (view?.parentTitle ?? null));
  const inheritLabel = $derived(parentTitle === null ? t("collaboration.share.generalAccess.inherit") : t("collaboration.share.generalAccess.inheritNamed", parentTitle));
  const foundingOptions = $derived([
    { value: GENERAL_INHERIT, label: inheritLabel, summary: t("collaboration.share.generalAccess.inheritSummary") },
    { value: GENERAL_RESTRICTED, label: t("collaboration.share.generalAccess.restricted"), summary: t("collaboration.share.generalAccess.foundingRestrictedSummary") },
  ]);

  $effect(() => {
    const opened: ShareTarget = { scope: { kind, rootKey }, title };
    untrack(() => sharing.open(opened));
    return () => sharing.close();
  });

  function request(change: ShareRequest): void {
    confirmingStop = false;
    sharing.submit(change);
  }

  function chooseMembership(value: string): void {
    sharing.chooseMembership(value === GENERAL_RESTRICTED ? "restricted" : "inherit");
  }
</script>

{#snippet failureNotice()}
  {#if failureText !== null}
    <Notice message={failureText} onRetry={() => sharing.retry()} {retryLabel} onDismiss={canDismiss ? () => sharing.dismissError() : undefined} copy={false} />
  {/if}
{/snippet}

{#snippet content(mobile: boolean)}
  <header class={cn("flex items-start gap-2", mobile ? "min-h-14 border-b border-border/70 px-4 py-2" : "px-3 pt-3 pb-2")}>
    <div class="min-w-0 flex-1">
      <h2 class="text-panel font-semibold">{t("collaboration.share.title")}</h2>
      <p class="truncate text-panel-detail text-muted-foreground" dir="auto">{title}</p>
    </div>
    {#if mobile}
      <button type="button" class="grid size-12 shrink-0 place-items-center rounded-floating-item active:bg-accent" aria-label={t("collaboration.share.close")} onclick={onClose}><X size={18} /></button>
    {/if}
  </header>

  <div class={cn("flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto", mobile ? "px-4 py-3" : "px-3 pb-3")} aria-busy={sharing.busy}>
    {#if flow.phase === "loading"}
      <Loading layout="rows" rows={3} label={t("collaboration.share.loading")} />
    {:else if flow.phase === "summarizing"}
      <Loading layout="rows" rows={3} label={t("collaboration.share.summary.loading")} />
    {:else if view === null || access === null}
      {@render failureNotice()}
    {:else}
      {#if failureText !== null}{@render failureNotice()}{/if}

      {#if access.sharing !== "shared"}
        <div class="flex flex-col gap-2 py-1">
          <div>
            <h3 class="text-panel font-medium">{t("collaboration.share.privateHeading")}</h3>
            <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.privateDescription")}</p>
          </div>
          {#if summary !== null}
            <section class="flex flex-col gap-1" aria-label={t("collaboration.share.summary.heading")}>
              <div class="menu-label -mx-2">{t("collaboration.share.summary.heading")}</div>
              {#if summaryIsEmpty(summary)}
                <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.summary.empty")}</p>
              {:else}
                <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.summary.includes")}</p>
                <dl class="grid grid-cols-[1fr_auto] gap-x-3 gap-y-0.5 text-panel">
                  {#each summaryItems(summary) as item (item.kind)}
                    <dt>{t(`collaboration.share.summary.${item.kind}`)}</dt>
                    <dd class="text-end tabular-nums">{formatNumber(localization.locale, item.count)}</dd>
                  {/each}
                </dl>
                {#if formatAssetBytes(localization.locale, summary.assetBytes) !== null}
                  <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.summary.size", formatAssetBytes(localization.locale, summary.assetBytes) ?? "")}</p>
                {/if}
              {/if}
              <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.summary.personal")}</p>
            </section>
          {/if}
          {#if choice !== null && choice.kind === "choose"}
            <div class="menu-label -mx-2">{t("collaboration.share.generalAccess.heading")}</div>
            <Select
              value={membership === "restricted" ? GENERAL_RESTRICTED : GENERAL_INHERIT}
              options={foundingOptions}
              ariaLabel={t("collaboration.share.generalAccess.label")}
              inline
              showSelectedSummary={false}
              disabled={sharing.busy}
              class="w-full"
              onChange={chooseMembership}
            />
          {:else if choice !== null && choice.kind === "closed"}
            <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.generalAccess.foundingClosed")}</p>
          {:else if choice !== null && choice.kind === "blocked"}
            <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.generalAccess.foundingBlocked")}</p>
          {/if}
          <button
            type="button"
            class="inline-flex h-(--control-height) w-fit items-center gap-1.5 rounded-floating-item bg-primary px-3 text-panel-detail font-medium text-primary-foreground disabled:opacity-40"
            disabled={sharing.busy || summary === null || choice?.kind === "blocked" || choice?.kind === "closed"}
            aria-busy={flow.phase === "submitting"}
            onclick={() => request({ kind: "share", membership })}
          >
            <Share2 size={14} /><span>{t("collaboration.share.shareAction")}</span>
          </button>
        </div>
      {:else}
        {#if view.canInvite}
          <ShareInvitePanel
            listedKeys={listedPersonKeys(view)}
            busy={sharing.busy}
            anchoredHere={view.anchoredHere}
            grantableLevels={view.grantableLevels}
            ownAccessEndsAt={view.ownAccessEndsAt}
            onRequest={request}
          />
          <ShareCodePanel
            scope={target.scope}
            {title}
            anchoredHere={view.anchoredHere}
            grantableLevels={view.grantableLevels}
            ownAccessEndsAt={view.ownAccessEndsAt}
          />
        {/if}

        <div class="menu-label -mx-2">{t("collaboration.share.people")}</div>
        <ul class="-mx-2 grid">
          {#each view.rows as row (row.key)}
            <ShareAccessRow
              {row}
              busy={sharing.busy}
              anchoredHere={view.anchoredHere}
              grantableLevels={view.grantableLevels}
              ownAccessEndsAt={view.ownAccessEndsAt}
              onRequest={request}
            />
          {:else}
            <li class="flex min-h-9 items-center gap-2.5 px-1.5">
              <LocalPersonAvatar size={26} />
              <span class="min-w-0 flex-1 truncate">{localName}</span>
              <MemberRoleChip label={t("collaboration.share.status.owner")} />
            </li>
          {/each}
        </ul>

        <ConnectivityLine />

        {#if notice !== null && noticeName !== null}
          <p class="flex items-start gap-2 text-panel-detail text-muted-foreground" role="status">
            <Check size={14} class="mt-0.5 shrink-0" aria-hidden="true" /><span>{t("collaboration.share.transfer.sent", noticeName)}</span>
          </p>
        {/if}

        {#if view.showGeneralAccess}
          <div class="menu-label -mx-2">{t("collaboration.share.generalAccess.heading")}</div>
          <div class="flex flex-col text-panel" role="group" aria-label={t("collaboration.share.generalAccess.label")}>
            <span>{view.restricted ? t("collaboration.share.generalAccess.restricted") : inheritLabel}</span>
            <span class="text-panel-detail text-muted-foreground">{view.restricted ? t("collaboration.share.generalAccess.restrictedSummary") : t("collaboration.share.generalAccess.inheritSummary")}</span>
            <span class="text-panel-detail text-muted-foreground">{t("collaboration.share.generalAccess.fixed")}</span>
          </div>
        {/if}

        {#if view.canStopSharing}
          {#if confirmingStop}
            <div class="flex flex-wrap items-center gap-2 pt-1">
              <button type="button" class="menu-item menu-item-destructive w-auto" disabled={sharing.busy || !view.anchoredHere} onclick={() => request({ kind: "stopSharing" })}>{t("collaboration.share.stop.confirm")}</button>
              <button type="button" class="menu-item w-auto" onclick={() => { confirmingStop = false; }}>{t("collaboration.share.stop.cancel")}</button>
            </div>
          {:else}
            <button type="button" class="menu-item menu-item-destructive -mx-2" disabled={sharing.busy || !view.anchoredHere} onclick={() => { confirmingStop = true; }}>
              <span class="flex min-w-0 flex-col text-start">
                <span>{t("collaboration.share.stop.action")}</span>
                <span class="text-panel-detail text-muted-foreground">{view.anchoredHere ? t("collaboration.share.stop.description") : t("collaboration.share.anchoredElsewhere")}</span>
              </span>
            </button>
          {/if}
        {/if}
      {/if}
    {/if}
  </div>
{/snippet}

{#if mobileLayout}
  <ProjectPickerMobileDialog label={t("collaboration.share.dialogLabel", title)} closeLabel={t("collaboration.share.close")} {onClose}>
    <div class="surface-floating flex h-full min-h-0 flex-col overflow-hidden" data-floating-root data-share-dialog>
      {@render content(true)}
    </div>
  </ProjectPickerMobileDialog>
{:else if anchor}
  <div
    class="surface-floating fixed z-80 flex flex-col overflow-hidden outline-none"
    role="dialog"
    aria-label={t("collaboration.share.dialogLabel", title)}
    tabindex="-1"
    data-floating-root
    data-app-floating-surface
    data-share-dialog
    use:floatPanel={{ anchor, width: FLOATING_WIDTH.lg, horizontalAlign: "end", dismissEnabled: true, onDismiss: onClose }}
  >
    {@render content(false)}
  </div>
{/if}

