<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import { loadScopeAccess, type CollaborationErrorCode, type ScopeAccess, type ScopeCode, type ScopeLapsedChange, type ScopeRef } from "$lib/api/collaboration";
  import type { ParticipantSelection } from "$lib/components/contacts/model";
  import MemberList from "$lib/components/contacts/MemberList.svelte";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import { addedFullName, ownRowName } from "$lib/contacts/names";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import type { DeliverySubject } from "$lib/components/invitations/connectivity";
  import { buildAccessView, clampEndsAt, groupAccessRows, inviteLevelFor, listedPersonKeys, memberChangesWait, projectGuests, readOnlyRow, type AccessRow, type GuestRow } from "$lib/components/sharing/access-list";
  import EarlierShareList from "$lib/components/sharing/EarlierShareList.svelte";
  import { NO_ROW_EDITOR, reconcileRowEditor, rowEditorFor, withRowEditor, type RowAction, type RowEditorState } from "$lib/components/sharing/row-editor";
  import ShareAccessRow from "$lib/components/sharing/ShareAccessRow.svelte";
  import ShareFirstShare from "$lib/components/sharing/ShareFirstShare.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import ShareScopeCodes from "$lib/components/sharing/ShareScopeCodes.svelte";
  import { codeRowKey, sameScope } from "$lib/components/sharing/scope-codes";
  import { earlierShareKey, requestPlace, samePlace, type FirstShare, type RequestPlace, type ShareRequest } from "$lib/components/sharing/sharing-flow";
  import { requestedChangeOf } from "$lib/components/sharing/requested-changes";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getScopeCodes } from "$lib/stores/scope-codes.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getSharing } from "$lib/stores/sharing.svelte";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The project's members and every sharing change, in place, laid out like a channel's member list: Add people beside
   * the heading, then one row per person with access, still joining, invited, or whose access ended, each with its
   * level and its X, then the guests, who reach only items inside the project that were shared on their own. A long
   * list shows its first rows and a summary that opens the rest. The invite codes still out follow as rows of their
   * own, then a quiet action that generates another. Stop sharing lives with the project actions. A private project
   * offers the same controls, and its first invite or code shares it. A phone shows who has access without changes,
   * and the section hides where this device never shares.
   */
  let {
    projectId,
    projectName,
    onClose,
    changesWait = $bindable(false),
    changesFlash = $bindable(0),
    delivery = $bindable(null),
  }: {
    projectId: string;
    projectName: string;
    /** Set while a member change asked for here waits for the project's anchor on another computer. */
    changesWait?: boolean;
    /** Bumped each time a member change is asked for that waits for the anchor, so the line that says so flashes. */
    changesFlash?: number;
    /** How the project's changes travel, for the footer line that names a server problem; null until read. */
    delivery?: DeliverySubject | null;
    /** Closes the project settings, when a change takes the viewer out of the project or opens Settings. */
    onClose: () => void;
  } = $props();

  const AVATAR_SIZE = 26;

  const localization = getLocalization();
  const { t } = localization;
  const contacts = getContacts();
  const preferences = getPreferences();
  const people = getProjectPeople();
  const sharing = getSharing();
  const invitations = getInvitations();
  const launcher = getSettingsLauncher();
  const scopeCodes = getScopeCodes();
  /** Sharing changes and invite codes need a computer; a phone only reads who has access. */
  const desktopActions = __GANBARU_BUILD_PLATFORM__ !== "android";

  let editor = $state.raw<RowEditorState>(NO_ROW_EDITOR);
  let pickerOpen = $state(false);
  let addButton = $state<HTMLButtonElement | null>(null);
  /** Whether a code request was running at the last check, so its end reads the code list again. */
  let issuing = false;

  const scope = $derived<ScopeRef>({ kind: "project", rootKey: projectId });
  const flow = $derived(sharing.state);
  const access = $derived(sharing.access);
  const view = $derived(access === null ? null : buildAccessView(access, sharing.requested));

  $effect(() => {
    changesWait = view !== null && memberChangesWait(view);
  });
  $effect(() => {
    delivery = access === null || hidden ? null : { delivery: access.sharing === "shared" ? access.delivery : undefined, isOwner: access.isOwner };
  });
  const choice = $derived(sharing.choice);
  const summaryRead = $derived(flow.phase === "ready" || flow.phase === "submitting" ? flow.summary : null);
  const isPrivate = $derived(access?.sharing === "private");
  const shareBlock = $derived(isPrivate ? (access?.shareBlock ?? null) : null);
  /** This device never shares, so the section hides instead of failing. */
  const hidden = $derived(flow.phase === "loadFailed" && flow.error.code === "desktop_only");
  const localName = $derived(ownRowName(preferences.profileDisplayName, { suffix: t("chat.organization.youSuffix"), alone: t("contacts.you") }));
  /** The full name the viewer shares in their profile, when it adds to their display name. */
  const ownFullName = $derived(addedFullName([preferences.profileDisplayName], preferences.profileFullName));
  /** Invites offer the default level, capped by what the viewer may grant. */
  const inviteLevel = $derived(inviteLevelFor(view?.grantableLevels ?? []));
  const pendingPlace = $derived(sharing.pending === null ? null : requestPlace(sharing.pending));
  const failure = $derived(sharing.failure);
  const failurePlace = $derived(failure === null ? null : requestPlace(failure.request));
  const canStartInvite = $derived(
    desktopActions && view !== null && shareBlock === null && view.canInvite && view.anchoredHere && (!isPrivate || (summaryRead?.status === "loaded" && (choice === null || choice.kind === "none" || choice.kind === "choose"))),
  );
  const sentOffers = $derived(new Set(
    (invitations.data?.transfers ?? [])
      .filter((offer) => offer.direction === "sent" && offer.state === "open" && offer.scopeKind === "project" && offer.rootKey === projectId)
      .map((offer) => offer.candidateKey),
  ));
  /** People with access first, then people still joining or invited, then ended access, in one list. */
  const rows = $derived(view !== null && !isPrivate ? groupAccessRows(view.rows).flatMap((group) => group.rows) : []);
  const codesState = $derived(scopeCodes.state.phase === "open" ? scopeCodes.state : null);
  const codeCount = $derived(scopeCodes.codes.length);
  /** The open codes show as rows below the people, and a failed read of them shows in the same place. */
  const showCodes = $derived(codesState !== null && (codeCount > 0 || codesState.list.kind === "failed"));
  const inviting = $derived(isAt(pendingPlace, { kind: "invite" }));
  const generating = $derived(isAt(pendingPlace, { kind: "code" }));

  $effect(() => {
    const target: ScopeRef = { kind: "project", rootKey: projectId };
    const title = untrack(() => projectName);
    untrack(() => sharing.open({ scope: target, title, parent: null }));
    return () => {
      sharing.close();
      untrack(() => people.reload(target.rootKey));
    };
  });

  $effect(() => {
    if (!desktopActions) return;
    const target: ScopeRef = { kind: "project", rootKey: projectId };
    untrack(() => scopeCodes.open(target));
    return () => scopeCodes.close();
  });

  $effect(() => {
    const keys = new Set([...(view?.rows.map((row) => row.key) ?? []), ...scopeCodes.codes.map((code) => codeRowKey(code.id))]);
    const next = reconcileRowEditor(untrack(() => editor), keys);
    if (next !== untrack(() => editor)) editor = next;
  });

  // A code request that ends may have made a new code, so the list reads again.
  $effect(() => {
    const running = isAt(pendingPlace, { kind: "code" });
    if (issuing && !running) untrack(() => scopeCodes.refresh());
    issuing = running;
  });

  onMount(() => { invitations.start(); });

  /**
   * The read of the project's guests, made from the access of each item inside it that was shared on its own and has
   * people besides its owner. It belongs to the project and the access it was made from and carries its token, so a
   * late answer never lands on a newer read; a reload of the same project keeps the last guests on screen.
   */
  type GuestsRead =
    | { phase: "idle" }
    | { phase: "loading"; projectId: string; project: ScopeAccess; token: number; previous: GuestRow[] | null }
    | { phase: "loaded"; projectId: string; project: ScopeAccess; guests: GuestRow[] }
    | { phase: "failed"; projectId: string; project: ScopeAccess };

  let guestsRead = $state.raw<GuestsRead>({ phase: "idle" });
  let nextGuestsToken = 0;

  async function loadGuests(target: string, project: ScopeAccess): Promise<boolean> {
    const token = ++nextGuestsToken;
    const sameProject = guestsRead.phase !== "idle" && guestsRead.projectId === target;
    const previous = !sameProject ? null : guestsRead.phase === "loaded" ? guestsRead.guests : guestsRead.phase === "loading" ? guestsRead.previous : null;
    guestsRead = { phase: "loading", projectId: target, project, token, previous };
    const items = project.earlierShares.filter((share) => share.others > 0);
    try {
      const sources = await Promise.all(
        items.map(async (share) => ({ title: share.title, access: await loadScopeAccess({ kind: share.kind, rootKey: share.rootKey }) })),
      );
      if (guestsRead.phase !== "loading" || guestsRead.token !== token) return false;
      guestsRead = { phase: "loaded", projectId: target, project, guests: projectGuests(project, sources) };
      return true;
    } catch (error: unknown) {
      console.error("Load the project guests failed", error);
      if (guestsRead.phase !== "loading" || guestsRead.token !== token) return false;
      guestsRead = { phase: "failed", projectId: target, project };
      return false;
    }
  }

  // Each new answer for the project's access, such as one after a sharing change, reads the guests again.
  $effect(() => {
    const project = access !== null && access.sharing === "shared" ? access : null;
    const target = projectId;
    if (project === null) return;
    untrack(() => {
      if (guestsRead.phase !== "idle" && guestsRead.projectId === target && guestsRead.project === project) return;
      void loadGuests(target, project);
    });
  });

  /** The guests read as this project sees it: a read made for another project reads as idle. */
  const shownGuestsRead = $derived<GuestsRead>(guestsRead.phase !== "idle" && guestsRead.projectId === projectId ? guestsRead : { phase: "idle" });
  const guests = $derived(
    shownGuestsRead.phase === "loaded" ? shownGuestsRead.guests : shownGuestsRead.phase === "loading" ? shownGuestsRead.previous : null,
  );

  /** One row of the member list: a person with access to the project, or a guest of an item inside it. */
  type MemberListRow = { kind: "access"; row: AccessRow } | { kind: "guest"; guest: GuestRow };

  /** The member list's rows: the people above, then the guests once they are read. */
  const listRows = $derived<MemberListRow[]>([
    ...rows.map((row): MemberListRow => ({ kind: "access", row })),
    ...(access?.sharing === "shared" && guests !== null ? guests.map((guest): MemberListRow => ({ kind: "guest", guest })) : []),
  ]);

  function listRowKey(entry: MemberListRow): string {
    return entry.kind === "access" ? entry.row.key : `guest:${entry.guest.personKey}`;
  }

  function listRowName(entry: MemberListRow): string {
    return entry.kind === "access" ? rowName(entry.row) : guestName(entry.guest);
  }

  function retryGuests(): Promise<boolean> {
    return shownGuestsRead.phase === "idle" ? Promise.resolve(false) : loadGuests(shownGuestsRead.projectId, shownGuestsRead.project);
  }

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

  function guestName(guest: GuestRow): string {
    if (guest.isSelf) return localName;
    return guest.name ?? t("collaboration.share.unknownPerson");
  }

  /** Whether the section still shows the same project after a confirmation, so a late answer never acts on another. */
  function stillShowing(target: ScopeRef): boolean {
    const current = sharing.state;
    return current.phase === "ready" && sameScope(current.target.scope, target);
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
    const target = scope;
    if (!(await requestConfirmation(confirmation))) return;
    if (!stillShowing(target)) return;
    await submit(request);
  }

  function shareFor(): FirstShare | null {
    return isPrivate ? { membership: sharing.membership, keepSeparate: sharing.keepSeparate } : null;
  }

  /** Invites the chosen contacts one at a time, so the first invite of a private project shares it for the rest. */
  async function addPeople(selection: ParticipantSelection): Promise<void> {
    pickerOpen = false;
    if (inviteLevel === null) return;
    const level = inviteLevel;
    const target = scope;
    for (const contact of selection.contacts) {
      if (!stillShowing(target)) return;
      const sent = await submit({ kind: "invite", personKey: contact.publicKey, level, accessEndsAt: clampEndsAt(null, view?.ownAccessEndsAt ?? null), share: shareFor() });
      if (!sent) return;
    }
  }

  /**
   * Generates an invite code at the invite level that works for a week, and leaves it to its row in the list, which
   * offers the copy and changes its access and expiry.
   */
  function generateCode(): void {
    if (inviteLevel === null) return;
    void submit({ kind: "issueCode", level: inviteLevel, accessEndsAt: clampEndsAt(null, view?.ownAccessEndsAt ?? null), share: shareFor(), delivery: "list" });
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
            ? { title: t("collaboration.share.confirm.leave", projectName), message: t("collaboration.share.confirm.leaveMessage"), confirmLabel: t("collaboration.share.row.leave"), danger: true }
            : { title: t("collaboration.share.confirm.remove", name, t("collaboration.share.thisItem.project")), message: t(row.foundedPrivateChannels > 0 ? "collaboration.share.confirm.removeFounderMessage" : "collaboration.share.confirm.removeMessage"), confirmLabel: t("collaboration.share.row.remove"), danger: true },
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

  /** Asks before revoking a code, then revokes it only while the section still lists it for the same project. */
  async function revokeCode(code: ScopeCode): Promise<void> {
    const target = scope;
    const confirmed = await requestConfirmation({
      title: t("collaboration.share.codes.confirm"),
      message: t("collaboration.share.codes.confirmMessage"),
      confirmLabel: t("collaboration.share.codes.revoke"),
      danger: true,
    });
    const current = scopeCodes.state;
    if (!confirmed || current.phase !== "open" || !sameScope(current.scope, target)) return;
    if (!scopeCodes.codes.some((entry) => entry.id === code.id)) return;
    void scopeCodes.revoke(code.id);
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

<section class="flex flex-col gap-2" hidden={hidden} aria-busy={sharing.busy} data-project-members>
  <div class="flex min-w-0 items-center gap-1">
    <div class="min-w-0 flex-1">
      <ProjectSettingsSectionHeading label={t("projects.settings.members.heading")} />
    </div>
    {#if canStartInvite && view !== null}
      <button
        bind:this={addButton}
        type="button"
        class="row-text-action"
        aria-haspopup="dialog"
        aria-expanded={pickerOpen}
        aria-busy={inviting}
        disabled={sharing.blocked}
        data-project-members-add
        onclick={() => { pickerOpen = !pickerOpen; }}
      >
        {#if inviting}<Loading layout="inline" delay={0} />{:else}<UserRoundPlus size={13} />{/if}
        <span>{t("projects.settings.members.addPeople")}</span>
      </button>
    {/if}
  </div>

  {#if flow.phase === "loading" || flow.phase === "closed"}
    <Loading layout="rows" rows={2} label={t("projects.settings.members.loading")} />
  {:else if flow.phase === "loadFailed"}
    {#if !hidden}
      <Notice message={errorText(flow.error.code)} onRetry={sharing.canRetry ? () => sharing.retry() : undefined} retryLabel={t("collaboration.share.retry")} copy={false} />
    {/if}
  {:else if view !== null && access !== null}
    {#if desktopActions && isPrivate && shareBlock === null && summaryRead !== null && choice !== null}
      <ShareFirstShare
        summary={summaryRead}
        project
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
      <p class="px-1 text-panel-detail text-muted-foreground">{t(`collaboration.share.block.${shareBlock}`)}</p>
    {:else if !desktopActions && isPrivate}
      <p class="px-1 text-panel-detail text-muted-foreground">{t("collaboration.share.desktopOnly")}</p>
    {:else if desktopActions && view.canInvite && !view.anchoredHere}
      <p class="px-1 text-panel-detail text-muted-foreground">{t("collaboration.share.anchoredElsewhere")}</p>
    {/if}
    {@render placeFailure({ kind: "invite" })}

    {#each access.delivery?.lapsed ?? [] as lapsed (lapsed.personKey)}
      {@render lapsedChange(lapsed)}
    {/each}


    {@render placeFailure({ kind: "list" })}
    {#snippet memberRow(entry: MemberListRow)}
      {#if entry.kind === "access"}
        {@const row = entry.row}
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
        {@const guest = entry.guest}
        {@const name = guestName(guest)}
        <MemberRow {name} detail={t("projects.settings.members.guestItems", formatList(localization.locale, guest.items))} stacked>
          {#snippet avatar()}<SharePersonAvatar personKey={guest.personKey} {name} hue={guest.hue} isSelf={guest.isSelf} size={AVATAR_SIZE} />{/snippet}
        </MemberRow>
      {/if}
    {/snippet}
    {#snippet listFooter()}
      {#if showCodes && codesState !== null}
        <ShareScopeCodes
          state={codesState}
          disabled={sharing.blocked}
          grantableLevels={view.grantableLevels}
          onRevoke={(code) => void revokeCode(code)}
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
      {#if canStartInvite}
        <button
          type="button"
          class="row-text-action members-generate self-start"
          aria-busy={generating}
          disabled={sharing.blocked}
          data-project-members-generate-code
          onclick={generateCode}
        >
          {#if generating}<Loading layout="inline" delay={0} />{:else}<Plus size={13} />{/if}
          <span>{t("collaboration.share.codes.generate")}</span>
        </button>
      {/if}
      {@render placeFailure({ kind: "code" })}
    {/snippet}
    <MemberList
      title={t("projects.settings.members.heading")}
      rows={listRows}
      key={listRowKey}
      rowName={listRowName}
      others={(count) => t("chat.organization.otherMembers", count)}
      avatarSize={AVATAR_SIZE}
      row={memberRow}
      footer={listFooter}
    />

    {#if access.sharing === "shared"}
      {#if shownGuestsRead.phase === "failed"}
        <Notice message={t("projects.settings.members.guestsFailed")} onRetry={retryGuests} retryLabel={t("collaboration.share.retry")} copy={false} />
      {:else if guests === null}
        <Loading layout="rows" rows={1} label={t("projects.settings.members.loadingGuests")} />
      {/if}

      <EarlierShareList
        shares={sharing.earlierShares}
        stillOut={sharing.earlierStillOut}
        disabled={sharing.blocked}
        pendingKey={sharing.pending?.kind === "adoptEarlier" ? earlierShareKey(sharing.pending.share) : null}
        failureFor={(key) => failureAt({ kind: "row", key: `earlier:${key}` })}
        onAdopt={desktopActions && view.anchoredHere ? (share) => void submit({ kind: "adoptEarlier", share }) : undefined}
      />
    {/if}
  {/if}
</section>

{#if pickerOpen && addButton !== null && view !== null}
  <ParticipantPicker
    anchor={addButton}
    title={t("projects.settings.members.addPeople")}
    memberContactKeys={listedPersonKeys(view)}
    onConfirm={addPeople}
    onClose={() => { pickerOpen = false; }}
  />
{/if}

<style>
  /* The action follows the last row with a little room, so it reads as part of the list without looking like a member. */
  .members-generate { margin-block-start: 0.25rem; }
</style>
