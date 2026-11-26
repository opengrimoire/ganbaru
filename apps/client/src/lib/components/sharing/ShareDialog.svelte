<script lang="ts">
  import { untrack } from "svelte";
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
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getSharing } from "$lib/stores/sharing.svelte";
  import { cn } from "$lib/utils";
  import { buildAccessView, listedPersonKeys } from "./access-list";
  import ShareAccessRow from "./ShareAccessRow.svelte";
  import ShareInvitePanel from "./ShareInvitePanel.svelte";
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
  const { t } = getLocalization();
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
  const generalOptions = $derived([
    { value: GENERAL_INHERIT, label: t("collaboration.share.generalAccess.inherit"), summary: t("collaboration.share.generalAccess.inheritSummary") },
    { value: GENERAL_RESTRICTED, label: t("collaboration.share.generalAccess.restricted"), summary: t("collaboration.share.generalAccess.restrictedSummary") },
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

  function chooseGeneralAccess(value: string): void {
    const restricted = value === GENERAL_RESTRICTED;
    if (view && restricted !== view.restricted) request({ kind: "setRestricted", restricted });
  }
</script>

{#snippet failureNotice()}
  {#if failureText !== null}
    <Notice message={failureText} onRetry={() => sharing.retry()} {retryLabel} onDismiss={access === null ? undefined : () => sharing.dismissError()} copy={false} />
  {/if}
{/snippet}

{#snippet content(mobile: boolean)}
  <header class={cn("flex items-start gap-2", mobile ? "min-h-14 border-b border-border/70 px-4 py-2" : "px-3 pt-3 pb-2")}>
    <div class="min-w-0 flex-1">
      <h2 class="text-[0.933333rem] font-semibold">{t("collaboration.share.title")}</h2>
      <p class="truncate text-panel-detail text-muted-foreground" dir="auto">{title}</p>
    </div>
    {#if mobile}
      <button type="button" class="share-close" aria-label={t("collaboration.share.close")} onclick={onClose}><X size={18} /></button>
    {/if}
  </header>

  <div class={cn("flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto", mobile ? "px-4 py-3" : "px-3 pb-3")} aria-busy={sharing.busy}>
    {#if flow.phase === "loading"}
      <Loading layout="rows" rows={3} label={t("collaboration.share.loading")} />
    {:else if view === null || access === null}
      {@render failureNotice()}
    {:else}
      {#if failureText !== null}{@render failureNotice()}{/if}

      {#if access.sharing !== "shared"}
        <div class="flex flex-col gap-2 py-1">
          <div>
            <h3 class="text-[0.866667rem] font-medium">{t("collaboration.share.privateHeading")}</h3>
            <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.privateDescription")}</p>
          </div>
          <button type="button" class="share-action" disabled={sharing.busy} onclick={() => request({ kind: "share" })}>
            <Share2 size={14} /><span>{t("collaboration.share.shareAction")}</span>
          </button>
        </div>
      {:else}
        {#if view.canInvite}
          <ShareInvitePanel listedKeys={listedPersonKeys(view)} busy={sharing.busy} onRequest={request} />
        {/if}

        <div class="menu-label -mx-2">{t("collaboration.share.people")}</div>
        <ul class="-mx-2 grid">
          {#each view.rows as row (row.key)}
            <ShareAccessRow {row} busy={sharing.busy} onRequest={request} />
          {:else}
            <li class="flex min-h-9 items-center gap-2.5 px-1.5">
              <LocalPersonAvatar size={26} />
              <span class="min-w-0 flex-1 truncate">{localName}</span>
              <MemberRoleChip label={t("collaboration.share.status.owner")} />
            </li>
          {/each}
        </ul>

        {#if view.showGeneralAccess}
          <div class="menu-label -mx-2">{t("collaboration.share.generalAccess.heading")}</div>
          <Select
            value={view.restricted ? GENERAL_RESTRICTED : GENERAL_INHERIT}
            options={generalOptions}
            ariaLabel={t("collaboration.share.generalAccess.label")}
            inline
            showSelectedSummary={false}
            disabled={!view.canRestrict || sharing.busy}
            class="w-full"
            onChange={chooseGeneralAccess}
          />
        {/if}

        {#if view.canStopSharing}
          {#if confirmingStop}
            <div class="flex flex-wrap items-center gap-2 pt-1">
              <button type="button" class="share-danger" disabled={sharing.busy} onclick={() => request({ kind: "stopSharing" })}>{t("collaboration.share.stop.confirm")}</button>
              <button type="button" class="menu-item w-auto" onclick={() => { confirmingStop = false; }}>{t("collaboration.share.stop.cancel")}</button>
            </div>
          {:else}
            <button type="button" class="menu-item -mx-2 text-destructive" disabled={sharing.busy} onclick={() => { confirmingStop = true; }}>
              <span class="flex min-w-0 flex-col text-start">
                <span>{t("collaboration.share.stop.action")}</span>
                <span class="text-panel-detail text-muted-foreground">{t("collaboration.share.stop.description")}</span>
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
    <div class="surface-floating flex h-full min-h-0 flex-col overflow-hidden rounded-2xl" data-floating-root data-share-dialog>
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

<style>
  .share-close { display: grid; min-width: 3rem; min-height: 3rem; flex: 0 0 auto; place-items: center; border-radius: 0.75rem; }
  .share-close:active { background: var(--accent); }
  .share-action { display: inline-flex; min-height: 2rem; width: fit-content; align-items: center; gap: 0.375rem; border-radius: 0.375rem; background: var(--primary); color: var(--primary-foreground); padding-inline: 0.75rem; font-size: var(--panel-detail-font-size); font-weight: 500; }
  .share-action:disabled { opacity: 0.5; }
  .share-danger { min-height: 2rem; border-radius: 0.375rem; background: var(--destructive); color: var(--destructive-foreground, white); padding-inline: 0.75rem; font-size: var(--panel-detail-font-size); font-weight: 500; }
  .share-danger:disabled { opacity: 0.5; }
</style>
