<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Link from "@lucide/svelte/icons/link";
  import Ticket from "@lucide/svelte/icons/ticket";
  import X from "@lucide/svelte/icons/x";
  import type { CollaborationErrorCode, ScopeCode, ScopeLapsedChange, ScopeRef } from "$lib/api/collaboration";
  import { DEFAULT_INVITE_LEVEL, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import { floatPanel } from "$lib/components/contacts/float-panel";
  import ConnectivityLine from "$lib/components/invitations/ConnectivityLine.svelte";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import { activeConfirmation, requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { addedFullName, ownRowName } from "$lib/contacts/names";
  import { getScopeCodes } from "$lib/stores/scope-codes.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSharing } from "$lib/stores/sharing.svelte";
  import { cn } from "$lib/utils";
  import { moveMenuFocus } from "$lib/utils/menu-keyboard";
  import { escapeMenuSubmenu, forwardMenuSubmenuKey } from "$lib/utils/menu-submenu";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { buildAccessView, clampEndsAt, listedPersonKeys, memberChangesWait, readOnlyRow, type AccessRow } from "./access-list";
  import { NO_ROW_EDITOR, reconcileRowEditor, rowEditorFor, withRowEditor, type RowAction, type RowEditorState } from "./row-editor";
  import AgentGrantsPanel from "./AgentGrantsPanel.svelte";
  import ShareAccessRow from "./ShareAccessRow.svelte";
  import EarlierShareList from "./EarlierShareList.svelte";
  import ShareFirstShare from "./ShareFirstShare.svelte";
  import ShareInvitePanel from "./ShareInvitePanel.svelte";
  import ShareScopeCodes from "./ShareScopeCodes.svelte";
  import { codeRowKey, sameScope } from "./scope-codes";
  import { requestedChangeOf } from "./requested-changes";
  import { earlierShareKey, requestPlace, samePlace, type FirstShare, type RequestPlace, type ShareRequest, type ShareTarget } from "./sharing-flow";

  /**
   * The one Share dialog, for every kind of shared item, modelled on the Google Docs and Notion share panels: an "Add
   * people" field at the top, the people with access below it, and a footer with the invite code, the connectivity
   * hint, and Stop sharing. A private item shows what sharing it includes above the same field, and the first invite
   * shares it. Every change shows its spinner and its error in the place it was asked from. The footer lists the invite
   * codes this computer made for the item while any is outstanding. A phone shows who has access and says changes
   * happen on a computer.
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

  const localization = getLocalization();
  const { t } = localization;
  const contacts = getContacts();
  const preferences = getPreferences();
  const sharing = getSharing();
  const invitations = getInvitations();
  const launcher = getSettingsLauncher();
  const scopeCodes = getScopeCodes();
  /** Sharing changes and invite codes need a computer; a phone only reads who has access. */
  const desktopActions = __GANBARU_BUILD_PLATFORM__ !== "android";
  /** Items whose people can ask each other's agents for work, so the dialog offers agent grants. */
  const AGENT_SCOPE_KINDS: ReadonlySet<ScopeRef["kind"]> = new Set(["chat_channel", "chat_conversation"]);

  let editor = $state.raw<RowEditorState>(NO_ROW_EDITOR);
  let chosenLevel = $state<GrantableAccessLevel>(DEFAULT_INVITE_LEVEL);
  let invitePanel = $state<ReturnType<typeof ShareInvitePanel> | null>(null);
  let codesExpanded = $state(false);
  /** Bumped each time a member change is asked for that waits for the anchor, so the line that says so flashes. */
  let changesFlash = $state(0);
  /** Whether a code request was running at the last check, so its end reads the code list again. */
  let issuing = false;

  const kind = $derived(target.scope.kind);
  const rootKey = $derived(target.scope.rootKey);
  const title = $derived(target.title);
  const flow = $derived(sharing.state);
  const access = $derived(sharing.access);
  const view = $derived(access === null ? null : buildAccessView(access, sharing.requested));
  const choice = $derived(sharing.choice);
  const summaryRead = $derived(flow.phase === "ready" || flow.phase === "submitting" ? flow.summary : null);
  const isPrivate = $derived(access?.sharing === "private");
  /** Why a private item can't be shared from here; the dialog says it instead of offering the invite field. */
  const shareBlock = $derived(isPrivate ? (access?.shareBlock ?? null) : null);
  const localName = $derived(ownRowName(preferences.profileDisplayName, { suffix: t("chat.organization.youSuffix"), alone: t("collaboration.share.you") }));
  /** The full name the viewer shares in their profile, when it adds to their display name. */
  const ownFullName = $derived(addedFullName([preferences.profileDisplayName], preferences.profileFullName));
  const itemName = $derived(t(`collaboration.share.thisItem.${kind}`));
  const inviteLevel = $derived.by<GrantableAccessLevel>(() => {
    const levels = view?.grantableLevels ?? [];
    if (levels.includes(chosenLevel)) return chosenLevel;
    if (levels.includes(DEFAULT_INVITE_LEVEL)) return DEFAULT_INVITE_LEVEL;
    return levels[0] ?? chosenLevel;
  });
  const pendingPlace = $derived(sharing.pending === null ? null : requestPlace(sharing.pending));
  const failure = $derived(sharing.failure);
  const failurePlace = $derived(failure === null ? null : requestPlace(failure.request));
  const codeShown = $derived(flow.phase === "ready" && flow.result.kind === "codeShown" ? flow.result : null);
  const canStartInvite = $derived(
    desktopActions && view !== null && shareBlock === null && view.canInvite && view.anchoredHere && (!isPrivate || (summaryRead?.status === "loaded" && (choice === null || choice.kind === "none" || choice.kind === "choose"))),
  );
  const sentOffers = $derived(new Set(
    (invitations.data?.transfers ?? [])
      .filter((offer) => offer.direction === "sent" && offer.state === "open" && offer.scopeKind === kind && offer.rootKey === rootKey)
      .map((offer) => offer.candidateKey),
  ));
  const parentTitle = $derived(target.parent?.title ?? view?.parentTitle ?? null);
  const dismissEnabled = $derived(activeConfirmation() === null);

  $effect(() => {
    const scope: ScopeRef = { kind, rootKey };
    untrack(() => sharing.open({ scope, title: target.title, parent: target.parent ?? null }));
    return () => sharing.close();
  });

  $effect(() => {
    const keys = new Set([...(view?.rows.map((row) => row.key) ?? []), ...scopeCodes.codes.map((code) => codeRowKey(code.id))]);
    const next = reconcileRowEditor(untrack(() => editor), keys);
    if (next !== untrack(() => editor)) editor = next;
  });

  const codesState = $derived(scopeCodes.state.phase === "open" ? scopeCodes.state : null);
  const codeCount = $derived(scopeCodes.codes.length);
  /** The codes section shows while it is expanded and holds codes, or on its own when the list could not be read. */
  const showCodes = $derived(codesState !== null && ((codesExpanded && codeCount > 0) || codesState.list.kind === "failed"));

  $effect(() => {
    if (!desktopActions) return;
    const scope: ScopeRef = { kind, rootKey };
    codesExpanded = false;
    untrack(() => scopeCodes.open(scope));
    return () => scopeCodes.close();
  });

  // A code request that ends may have made a new code, so the list reads again.
  $effect(() => {
    const running = isAt(pendingPlace, { kind: "code" });
    if (issuing && !running) untrack(() => scopeCodes.refresh());
    issuing = running;
  });
  onMount(() => { invitations.start(); });

  function errorText(code: CollaborationErrorCode): string {
    return t(`collaboration.share.error.${code}`);
  }

  function isAt(place: RequestPlace | null, wanted: RequestPlace): boolean {
    return place !== null && samePlace(place, wanted);
  }

  function failureAt(wanted: RequestPlace): { message: string; onRetry: (() => void) | undefined; onDismiss: () => void } | null {
    if (failure === null || !isAt(failurePlace, wanted)) return null;
    return {
      message: errorText(failure.error.code),
      onRetry: sharing.canRetry ? () => sharing.retry() : undefined,
      onDismiss: () => sharing.dismissResult(),
    };
  }

  function rowName(row: AccessRow): string {
    if (row.isSelf) return localName;
    return row.name ?? t("collaboration.share.unknownPerson");
  }

  /** The full name shown under a person: the viewer's own from their profile, a contact's from their card. */
  function rowFullName(row: AccessRow): string | null {
    if (row.isSelf) return ownFullName;
    return contacts.contacts.find((contact) => contact.publicKey === row.personKey)?.fullName ?? null;
  }

  /** Whether the dialog still shows the same item after a confirmation, so a late answer never acts on another. */
  function stillShowing(scope: ScopeRef): boolean {
    const current = sharing.state;
    return current.phase === "ready" && current.target.scope.kind === scope.kind && current.target.scope.rootKey === scope.rootKey;
  }

  async function submit(request: ShareRequest): Promise<boolean> {
    const waits = view !== null && !view.anchoredHere && requestedChangeOf(request) !== null;
    const result = await sharing.submit(request);
    if (result === "left") {
      onClose();
      return true;
    }
    const done = result === "done" && sharing.failure === null;
    if (done && waits) changesFlash += 1;
    return done;
  }

  async function confirmThen(confirmation: Parameters<typeof requestConfirmation>[0], request: ShareRequest): Promise<void> {
    const scope: ScopeRef = { kind, rootKey };
    if (!(await requestConfirmation(confirmation))) return;
    if (!stillShowing(scope)) return;
    await submit(request);
  }

  function shareFor(): FirstShare | null {
    return isPrivate ? { membership: sharing.membership, keepSeparate: sharing.keepSeparate } : null;
  }

  function adoptEarlier(share: ScopeRef): void {
    void submit({ kind: "adoptEarlier", share });
  }

  function invite(personKey: string): Promise<boolean> {
    return submit({ kind: "invite", personKey, level: inviteLevel, accessEndsAt: clampEndsAt(null, view?.ownAccessEndsAt ?? null), share: shareFor() });
  }

  function copyCode(): void {
    void submit({ kind: "issueCode", level: inviteLevel, accessEndsAt: clampEndsAt(null, view?.ownAccessEndsAt ?? null), share: shareFor(), delivery: "copy" });
  }

  function rowAction(row: AccessRow, action: RowAction): void {
    const name = rowName(row);
    switch (action.kind) {
      case "setLevel": {
        const request: ShareRequest = { kind: "setLevel", personKey: row.personKey, level: action.level, accessEndsAt: clampEndsAt(row.accessEndsAt, view?.ownAccessEndsAt ?? null) };
        if (action.level === "full_access") {
          void confirmThen(
            { title: t("collaboration.share.confirm.fullAccess", name), message: t("collaboration.share.confirm.fullAccessMessage", name), confirmLabel: t("collaboration.share.confirm.fullAccessConfirm") },
            request,
          );
        } else {
          void submit(request);
        }
        return;
      }
      case "setEndDate":
        void submit({ kind: "setEndDate", personKey: row.personKey, capabilities: row.capabilities, accessEndsAt: clampEndsAt(action.accessEndsAt, view?.ownAccessEndsAt ?? null) });
        return;
      case "remove":
        void confirmThen(
          row.isSelf
            ? { title: t("collaboration.share.confirm.leave", title), message: t("collaboration.share.confirm.leaveMessage"), confirmLabel: t("collaboration.share.row.leave"), danger: true }
            : { title: t("collaboration.share.confirm.remove", name, itemName), message: t(row.foundedPrivateChannels > 0 ? "collaboration.share.confirm.removeFounderMessage" : "collaboration.share.confirm.removeMessage"), confirmLabel: t("collaboration.share.row.remove"), danger: true },
          { kind: "remove", personKey: row.personKey },
        );
        return;
      case "withdraw":
        if (row.invitationId === null) return;
        void confirmThen(
          { title: t("collaboration.share.confirm.withdraw", name), message: t("collaboration.share.confirm.withdrawMessage"), confirmLabel: t("collaboration.share.row.withdraw"), cancelLabel: t("collaboration.share.confirm.keepInvitation"), danger: true },
          { kind: "withdraw", invitationId: row.invitationId },
        );
        return;
      case "transfer":
        void confirmThen(
          { title: t("collaboration.share.confirm.transfer", name), message: t("collaboration.share.confirm.transferMessage", name), confirmLabel: t("collaboration.share.confirm.transferConfirm") },
          { kind: "transferOwnership", personKey: row.personKey },
        );
        return;
    }
  }

  /** Asks before revoking a code, then revokes it only while the dialog still lists it for the same item. */
  async function revokeCode(code: ScopeCode): Promise<void> {
    const scope: ScopeRef = { kind, rootKey };
    const confirmed = await requestConfirmation({
      title: t("collaboration.share.codes.confirm"),
      message: t("collaboration.share.codes.confirmMessage"),
      confirmLabel: t("collaboration.share.codes.revoke"),
      danger: true,
    });
    const current = scopeCodes.state;
    if (!confirmed || current.phase !== "open" || !sameScope(current.scope, scope)) return;
    if (!scopeCodes.codes.some((entry) => entry.id === code.id)) return;
    void scopeCodes.revoke(code.id);
  }

  function stopSharing(): void {
    void confirmThen(
      { title: t("collaboration.share.confirm.stop"), message: t(kind === "project" ? "collaboration.share.confirm.stopMessageProject" : "collaboration.share.confirm.stopMessage"), confirmLabel: t("collaboration.share.confirm.stopConfirm"), danger: true },
      { kind: "stopSharing" },
    );
  }

  function openContacts(): void {
    onClose();
    launcher.open("contacts", { contactsTab: "contacts" });
  }

  function openInvitations(): void {
    onClose();
    launcher.open("contacts", { contactsTab: "invitations" });
  }

  /** Sends the person to Sent invitations, where a code someone used is approved or declined. */
  function reviewSent(): void {
    invitations.showDirection("sent");
    openInvitations();
  }

  /** Closes an open submenu, then a row's menu, before Escape reaches the dialog. */
  function handleEscape(): boolean {
    if (escapeMenuSubmenu(document.activeElement)) return true;
    if (editor.kind === "none") return false;
    editor = NO_ROW_EDITOR;
    return true;
  }

  /**
   * The dialog's keyboard layer stops keys before they reach elements, so a submenu and an open row menu take their
   * keys here.
   */
  function handleKeydown(event: KeyboardEvent): void {
    if (editor.kind === "menu") {
      if (forwardMenuSubmenuKey(event)) return;
      const menu = document.querySelector<HTMLElement>("[data-share-row-menu]");
      if (menu !== null && moveMenuFocus(menu, event.key)) event.preventDefault();
      return;
    }
    invitePanel?.handleKeydown(event);
  }
</script>

{#snippet lapsedChange(lapsed: ScopeLapsedChange)}
  {@const name = lapsed.name ?? t("collaboration.share.unknownPerson")}
  {#if lapsed.resendable && desktopActions}
    {@const place: RequestPlace = { kind: "lapsed", personKey: lapsed.personKey }}
    <Notice tone="warning" role="status" copy={false} message={t(`collaboration.connectivity.lapsedResend.${lapsed.change}`, name)}>
      {#snippet actions()}
        <button type="button" class="notice-action-text" disabled={sharing.blocked} aria-busy={isAt(pendingPlace, place) || undefined} onclick={() => submit({ kind: "sendAgain", personKey: lapsed.personKey })}>{t("collaboration.connectivity.sendAgain")}</button>
      {/snippet}
    </Notice>
    {@render placeFailure(place)}
  {:else}
    <Notice tone="warning" role="status" copy={false} message={t(`collaboration.connectivity.lapsed.${lapsed.change}`, name)} />
  {/if}
{/snippet}

{#snippet placeFailure(wanted: RequestPlace)}
  {@const entry = failureAt(wanted)}
  {#if entry !== null}
    <Notice message={entry.message} onRetry={entry.onRetry} retryLabel={t("collaboration.share.retry")} onDismiss={entry.onDismiss} copy={false}>
      {#snippet actions()}
        {#if failure?.error.code === "no_mailbox"}
          <button type="button" class="notice-action-text" onclick={openInvitations}>{t("collaboration.share.setUpInvitations")}</button>
        {/if}
      {/snippet}
    </Notice>
  {/if}
{/snippet}

{#snippet content(mobile: boolean)}
  <header class={cn("flex items-center gap-2", mobile ? "min-h-14 border-b border-border/70 px-4 py-2" : "px-3 pt-3 pb-2")}>
    <h2 class="min-w-0 flex-1 truncate text-panel font-semibold" dir="auto">{t("collaboration.share.dialogLabel", title)}</h2>
    {#if mobile}
      <button type="button" class="grid size-12 shrink-0 place-items-center rounded-floating-item active:bg-accent" aria-label={t("collaboration.share.close")} onclick={onClose}><X size={18} /></button>
    {/if}
  </header>

  <div use:scrollEdgeFadeAction class={cn("flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto", mobile ? "px-4 py-3" : "px-3 pb-3")} aria-busy={sharing.busy}>
    {#if flow.phase === "loading" || flow.phase === "closed"}
      <Loading layout="rows" rows={3} label={t("collaboration.share.loading")} />
    {:else if flow.phase === "loadFailed"}
      <Notice
        message={errorText(flow.error.code)}
        onRetry={sharing.canRetry ? () => sharing.retry() : undefined}
        retryLabel={t("collaboration.share.retry")}
        onDismiss={sharing.canRetry ? undefined : onClose}
        copy={false}
      />
    {:else if view !== null && access !== null}
      {#if desktopActions && isPrivate && shareBlock === null && summaryRead !== null && choice !== null}
        <ShareFirstShare
          summary={summaryRead}
          project={kind === "project"}
          {choice}
          membership={sharing.membership}
          kept={sharing.keepSeparate}
          disabled={sharing.blocked}
          onChooseMembership={(membership) => sharing.chooseMembership(membership)}
          onKeepSeparate={(share, separate) => sharing.setKeepSeparate(share, separate)}
          onRetrySummary={() => sharing.retrySummary()}
        />
      {/if}

      {#if access.sharing === "pending"}
        {#if flow.phase === "ready" && flow.result.kind === "finishStalled"}
          <Notice message={t("collaboration.share.finishStalled")} onRetry={() => sharing.retry()} retryLabel={t("collaboration.share.retry")} copy={false} />
        {:else if failureAt({ kind: "finish" }) === null}
          <Loading layout="inline" delay={0} label={t("collaboration.share.finishing")} showLabel />
        {/if}
        {@render placeFailure({ kind: "finish" })}
      {:else if shareBlock !== null}
        <p class="text-panel-detail text-muted-foreground">{t(`collaboration.share.block.${shareBlock}`)}</p>
      {:else if !desktopActions}
        <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.desktopOnly")}</p>
      {:else if view.canInvite && !view.anchoredHere}
        <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.anchoredElsewhere")}</p>
      {:else if canStartInvite}
        <ShareInvitePanel
          bind:this={invitePanel}
          listedKeys={listedPersonKeys(view)}
          level={inviteLevel}
          grantableLevels={view.grantableLevels}
          disabled={sharing.blocked}
          pending={isAt(pendingPlace, { kind: "invite" })}
          onLevelChange={(level) => { chosenLevel = level; }}
          onInvite={invite}
          onOpenContacts={openContacts}
        />
      {/if}
      {@render placeFailure({ kind: "invite" })}

      {#each access.delivery?.lapsed ?? [] as lapsed (lapsed.personKey)}
        {@render lapsedChange(lapsed)}
      {/each}

      <section class="flex flex-col gap-1" aria-labelledby="share-people-heading">
        <h3 id="share-people-heading" class="menu-label -mx-2">{t("collaboration.share.people")}</h3>
        {@render placeFailure({ kind: "list" })}
        <ul class="-mx-2 grid">
          {#each view.rows as row (row.key)}
            <ShareAccessRow
              row={desktopActions ? row : readOnlyRow(row)}
              displayName={rowName(row)}
              fullName={rowFullName(row)}
              grantableLevels={view.grantableLevels}
              ownAccessEndsAt={view.ownAccessEndsAt}
              anchoredHere={view.anchoredHere}
              ownershipOffered={sentOffers.has(row.personKey)}
              disabled={sharing.blocked}
              pending={isAt(pendingPlace, { kind: "row", key: row.key })}
              failure={failureAt({ kind: "row", key: row.key })}
              editor={rowEditorFor(editor, row.key)}
              onEditorChange={(next) => { editor = withRowEditor(row.key, next); }}
              onAction={(action) => rowAction(row, action)}
            />
          {:else}
            <ShareAccessRow
              row={{ key: "self", kind: "owner", personKey: "", name: localName, hue: 0, isSelf: true, level: "owner", capabilities: [], accessEndsAt: null, expiresAt: null, parentTitle: null, foundedPrivateChannels: 0, invitationId: null, waiting: null, actions: { setLevel: false, setEndDate: false, remove: false, withdraw: false, restore: false, transfer: "none" } }}
              displayName={localName}
              fullName={ownFullName}
              grantableLevels={[]}
              ownAccessEndsAt={null}
              anchoredHere={view.anchoredHere}
              ownershipOffered={false}
              disabled
              pending={false}
              failure={null}
              editor={{ kind: "none" }}
              onEditorChange={() => undefined}
              onAction={() => undefined}
            />
          {/each}
        </ul>
      </section>

      {#if access.sharing === "shared" && AGENT_SCOPE_KINDS.has(kind)}
        <AgentGrantsPanel place={{ kind: "scope", scope: { kind, rootKey } }} headingClass="menu-label -mx-2" onBeforeOpenSettings={onClose} />
      {/if}

      {#if view.showGeneralAccess}
        <section class="flex flex-col gap-0.5" aria-labelledby="share-general-heading">
          <h3 id="share-general-heading" class="menu-label -mx-2">{t("collaboration.share.generalAccess.heading")}</h3>
          <p class="text-panel">
            {#if view.restricted}{t("collaboration.share.generalAccess.restricted")}
            {:else if parentTitle !== null}{t("collaboration.share.generalAccess.inheritNamed", parentTitle)}
            {:else}{t("collaboration.share.generalAccess.inherit")}{/if}
          </p>
        </section>
      {/if}

      {#if !isPrivate}
        <EarlierShareList
          shares={sharing.earlierShares}
          stillOut={sharing.earlierStillOut}
          disabled={sharing.blocked}
          pendingKey={sharing.pending?.kind === "adoptEarlier" ? earlierShareKey(sharing.pending.share) : null}
          failureFor={(key) => failureAt({ kind: "row", key: `earlier:${key}` })}
          onAdopt={desktopActions && access.sharing === "shared" && view.anchoredHere ? adoptEarlier : undefined}
        />
      {/if}

      {#if codeShown !== null}
        <div class="flex flex-col gap-1.5">
          <label class="text-panel-detail text-muted-foreground" for="share-code-text">{t("collaboration.share.code.notCopied")}</label>
          <textarea id="share-code-text" class="field min-h-20 font-mono text-panel-detail break-all" readonly value={codeShown.text} onfocus={(event) => event.currentTarget.select()}></textarea>
          <button type="button" class="menu-item w-auto self-end" onclick={() => sharing.dismissResult()}>{t("collaboration.share.code.done")}</button>
        </div>
      {/if}
      {#if showCodes && codesState !== null}
        <ShareScopeCodes
          state={codesState}
          heading={t("collaboration.share.codes.heading")}
          disabled={sharing.blocked}
          onRevoke={(code) => void revokeCode(code)}
          grantableLevels={view?.grantableLevels ?? []}
          {editor}
          onEditorChange={(next) => { editor = next; }}
          onSetAccess={(code, capabilities) => void scopeCodes.setAccess(code.id, capabilities)}
          onSetExpiry={(code, expiresAt) => void scopeCodes.setExpiry(code.id, expiresAt)}
          onRetryChange={() => scopeCodes.retryChange()}
          onRetryList={() => scopeCodes.refresh()}
          onReview={reviewSent}
          onDismissChange={() => scopeCodes.dismissChange()}
        />
      {/if}
      {@render placeFailure({ kind: "code" })}
      {@render placeFailure({ kind: "stop" })}
    {/if}
  </div>

  {#if view !== null && access !== null && flow.phase !== "loadFailed"}
    {@const showCode = canStartInvite}
    {@const showStop = desktopActions && view.canStopSharing && view.anchoredHere}
    {@const showCodesAction = desktopActions && codeCount > 0}
    {@const changesWait = memberChangesWait(view)}
    {#if showCode || showStop || showCodesAction || access.sharing === "shared" || changesWait}
      <footer class={cn("flex flex-col gap-2 border-t border-border/70", mobile ? "px-4 py-3" : "px-3 py-2.5")}>
        <!-- A server problem and the wait for the owner's computer share one line, and the problem comes first. -->
        {#snippet waitLine()}
          {#if changesWait}
            {#key changesFlash}
              <p class={cn("-mx-1.5 self-start rounded-md px-1.5 py-0.5 text-panel-detail text-muted-foreground", changesFlash > 0 && "attention-flash")} role="status">{t("collaboration.share.changesWait")}</p>
            {/key}
          {/if}
        {/snippet}
        <ConnectivityLine
          class="text-panel-detail"
          delivery={access.sharing === "shared" ? access.delivery : undefined}
          isOwner={access.isOwner}
          onRefresh={sharing.refresh}
          onBeforeOpen={onClose}
          fallback={waitLine}
        />
        {#if showCode || showStop || showCodesAction}
          <div class="flex flex-wrap items-center justify-between gap-2">
            {#if showCode}
              <button type="button" class="menu-item -mx-2 w-auto" disabled={sharing.blocked} aria-busy={isAt(pendingPlace, { kind: "code" })} onclick={copyCode}>
                {#if isAt(pendingPlace, { kind: "code" })}<Loading layout="inline" delay={0} />{:else}<Link size={14} aria-hidden="true" />{/if}
                <span>{t("collaboration.share.invite.copyCode")}</span>
              </button>
            {/if}
            {#if showCodesAction}
              <button type="button" class="menu-item -mx-2 w-auto" aria-expanded={codesExpanded} onclick={() => { codesExpanded = !codesExpanded; }}>
                <Ticket size={14} aria-hidden="true" />
                <span>{t("collaboration.share.codes.action", codeCount)}</span>
              </button>
            {/if}
            {#if showStop}
              <button type="button" class="menu-item menu-item-destructive -mx-2 ms-auto w-auto" disabled={sharing.blocked} aria-busy={isAt(pendingPlace, { kind: "stop" })} onclick={stopSharing}>
                {#if isAt(pendingPlace, { kind: "stop" })}<Loading layout="inline" delay={0} />{/if}
                <span>{t("collaboration.share.stop.action")}</span>
              </button>
            {/if}
          </div>
        {/if}
      </footer>
    {/if}
  {/if}
{/snippet}

{#if mobileLayout}
  <BottomSheet
    label={t("collaboration.share.dialogLabel", title)}
    {onClose}
    onEscape={handleEscape}
    onKeydown={handleKeydown}
    rootAttributes={{ "data-floating-root": true, "data-share-dialog": true }}
  >
    {@render content(true)}
  </BottomSheet>
{:else if anchor}
  <div
    class="surface-floating fixed z-80 flex flex-col overflow-hidden outline-none"
    role="dialog"
    aria-label={t("collaboration.share.dialogLabel", title)}
    tabindex="-1"
    data-floating-root
    data-app-floating-surface
    data-share-dialog
    use:floatPanel={{
      anchor,
      width: FLOATING_WIDTH.lg,
      horizontalAlign: "end",
      dismissEnabled,
      onDismiss: onClose,
      onEscape: handleEscape,
      onKeydown: handleKeydown,
    }}
  >
    {@render content(false)}
  </div>
{/if}
