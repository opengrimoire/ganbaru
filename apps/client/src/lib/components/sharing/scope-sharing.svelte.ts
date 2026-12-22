import { onMount, untrack } from "svelte";
import type { CollaborationErrorCode, ScopeCode, ScopeRef } from "$lib/api/collaboration";
import type { ParticipantSelection } from "$lib/components/contacts/model";
import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
import { addedFullName, ownRowName } from "$lib/contacts/names";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { getContacts } from "$lib/stores/contacts.svelte";
import { getInvitations } from "$lib/stores/invitations.svelte";
import { getPreferences } from "$lib/stores/preferences.svelte";
import { getScopeCodes } from "$lib/stores/scope-codes.svelte";
import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
import { getSharing } from "$lib/stores/sharing.svelte";
import { buildAccessView, clampEndsAt, groupAccessRows, inviteLevelFor, memberChangesWait, type AccessRow } from "./access-list";
import { requestedChangeOf } from "./requested-changes";
import { NO_ROW_EDITOR, reconcileRowEditor, type RowAction, type RowEditorState } from "./row-editor";
import { codeRowKey, sameScope } from "./scope-codes";
import { askForInvitationSetup } from "./invitation-setup";
import { requestPlace, samePlace, type ChildMembership, type RequestPlace, type ShareRequest } from "./sharing-flow";

/** A failed change shown where it was asked for. */
export interface PlaceFailure {
  message: string;
  onRetry: (() => void) | undefined;
  onDismiss: () => void;
}

export interface ScopeSharingOptions {
  /** The scope the surface shows, read again whenever it changes. */
  scope: () => ScopeRef;
  title: () => string;
  /** Closes the surface, when a change takes the viewer out of the scope or opens Settings. */
  onClose: () => void;
  /** Runs after the surface stops showing a scope, so other views can read it again. */
  onScopeClosed?: (scope: ScopeRef) => void;
}

/**
 * The sharing state and changes of one scope, for a surface that edits its people in place, such as the project's
 * Members section and the channel dialog. It opens the scope while the surface is mounted, so call it during
 * component initialization.
 *
 * @param options The scope to show and how to close the surface.
 * @returns Reactive reads of the scope's access and the changes the surface offers.
 */
export function createScopeSharing(options: ScopeSharingOptions) {
  const { t } = getLocalization();
  const contacts = getContacts();
  const preferences = getPreferences();
  const sharing = getSharing();
  const invitations = getInvitations();
  const launcher = getSettingsLauncher();
  const scopeCodes = getScopeCodes();
  /** Sharing changes and invite codes need a computer; a phone only reads who has access. */
  const desktopActions = __GANBARU_BUILD_PLATFORM__ !== "android";

  let editor = $state.raw<RowEditorState>(NO_ROW_EDITOR);
  let changesFlash = $state(0);
  /** Whether a code request was running at the last check, so its end reads the code list again. */
  let issuing = false;

  const scopeKind = $derived(options.scope().kind);
  const rootKey = $derived(options.scope().rootKey);
  const flow = $derived(sharing.state);
  const access = $derived(sharing.access);
  const view = $derived(access === null ? null : buildAccessView(access, sharing.requested));
  const isPrivate = $derived(access?.sharing === "private");
  const shareBlock = $derived(isPrivate ? (access?.shareBlock ?? null) : null);
  const hidden = $derived(flow.phase === "loadFailed" && flow.error.code === "desktop_only");
  const localName = $derived(ownRowName(preferences.profileDisplayName, { suffix: t("chat.organization.youSuffix"), alone: t("contacts.you") }));
  const ownFullName = $derived(addedFullName([preferences.profileDisplayName], preferences.profileFullName));
  const inviteLevel = $derived(inviteLevelFor(view?.grantableLevels ?? []));
  const pendingPlace = $derived(sharing.pending === null ? null : requestPlace(sharing.pending));
  const failure = $derived(sharing.failure);
  const failurePlace = $derived(failure === null ? null : requestPlace(failure.request));
  const canStartInvite = $derived(desktopActions && shareBlock === null && view !== null && view.canInvite && view.anchoredHere);
  const offersInvite = $derived(canStartInvite || (desktopActions && view === null && !hidden));
  const sentOffers = $derived(new Set(
    (invitations.data?.transfers ?? [])
      .filter((offer) => offer.direction === "sent" && offer.state === "open" && offer.scopeKind === scopeKind && offer.rootKey === rootKey)
      .map((offer) => offer.candidateKey),
  ));
  const rows = $derived(view !== null && !isPrivate ? groupAccessRows(view.rows).flatMap((group) => group.rows) : []);
  const codesState = $derived(scopeCodes.state.phase === "open" ? scopeCodes.state : null);
  const showCodes = $derived(codesState !== null && (scopeCodes.codes.length > 0 || codesState.list.kind === "failed"));

  $effect(() => {
    const target: ScopeRef = { kind: scopeKind, rootKey };
    const title = untrack(options.title);
    untrack(() => sharing.open({ scope: target, title, parent: null }));
    return () => {
      sharing.close();
      untrack(() => options.onScopeClosed?.(target));
    };
  });

  $effect(() => {
    if (!desktopActions) return;
    const target: ScopeRef = { kind: scopeKind, rootKey };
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
    const running = isPending({ kind: "code" });
    if (issuing && !running) untrack(() => scopeCodes.refresh());
    issuing = running;
  });

  onMount(() => { invitations.start(); });

  function errorText(code: CollaborationErrorCode): string {
    return t(`collaboration.share.error.${code}`);
  }

  function isPending(place: RequestPlace): boolean {
    return pendingPlace !== null && samePlace(pendingPlace, place);
  }

  function failureAt(place: RequestPlace): PlaceFailure | null {
    if (failure === null || failurePlace === null || !samePlace(failurePlace, place)) return null;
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

  /** Whether the surface still shows the same scope after a wait, so a late answer never acts on another. */
  function stillShowing(target: ScopeRef): boolean {
    const current = sharing.state;
    return current.phase === "ready" && sameScope(current.target.scope, target);
  }

  async function submit(request: ShareRequest): Promise<boolean> {
    const waits = view !== null && !view.anchoredHere && requestedChangeOf(request) !== null;
    const result = await sharing.submit(request);
    if (result === "left") {
      options.onClose();
      return true;
    }
    const done = result === "done" && sharing.failure === null;
    if (done && waits) changesFlash += 1;
    return done;
  }

  async function confirmThen(confirmation: Parameters<typeof requestConfirmation>[0], request: ShareRequest): Promise<void> {
    const target = options.scope();
    if (!(await requestConfirmation(confirmation))) return;
    if (!stillShowing(target)) return;
    await submit(request);
  }

  function shareFor(): ChildMembership | null {
    return isPrivate ? sharing.membership : null;
  }

  /** Runs `start` when invitations can be sent, or asks for their setup first, so nothing is shared without it. */
  function startInvite(start: () => void): void {
    if (access === null || !canStartInvite) return;
    if (access.invitationsReady) start();
    else void askForInvitationSetup(t, openInvitations);
  }

  function clamped(endsAt: string | null): string | null {
    return clampEndsAt(endsAt, view?.ownAccessEndsAt ?? null);
  }

  /** Invites the chosen contacts one at a time, so the first invite of an unshared scope shares it for the rest. */
  async function addPeople(selection: ParticipantSelection): Promise<void> {
    if (inviteLevel === null) return;
    const level = inviteLevel;
    const target = options.scope();
    for (const contact of selection.contacts) {
      if (!stillShowing(target)) return;
      const sent = await submit({ kind: "invite", personKey: contact.publicKey, level, accessEndsAt: clamped(null), share: shareFor() });
      if (!sent) return;
    }
  }

  /**
   * Generates an invite code at the invite level that works for a week, and leaves it to its row in the list, which
   * offers the copy and changes its access and expiry.
   */
  function generateCode(): void {
    if (inviteLevel === null) return;
    const level = inviteLevel;
    startInvite(() => void submit({ kind: "issueCode", level, accessEndsAt: clamped(null), share: shareFor(), delivery: "list" }));
  }

  function rowAction(row: AccessRow, action: RowAction): void {
    const name = rowName(row);
    switch (action.kind) {
      case "setLevel": {
        const request: ShareRequest = { kind: "setLevel", personKey: row.personKey, level: action.level, accessEndsAt: clamped(row.accessEndsAt) };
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
        void submit({ kind: "setEndDate", personKey: row.personKey, capabilities: row.capabilities, accessEndsAt: clamped(action.accessEndsAt) });
        return;
      case "remove":
        void confirmThen(
          row.isSelf
            ? { title: t("collaboration.share.confirm.leave", options.title()), message: t("collaboration.share.confirm.leaveMessage"), confirmLabel: t("collaboration.share.row.leave"), danger: true }
            : { title: t("collaboration.share.confirm.remove", name, t(`collaboration.share.thisItem.${scopeKind}`)), message: t(row.foundedPrivateChannels > 0 ? "collaboration.share.confirm.removeFounderMessage" : "collaboration.share.confirm.removeMessage"), confirmLabel: t("collaboration.share.row.remove"), danger: true },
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

  function stopSharing(): void {
    void confirmThen(
      { title: t("collaboration.share.confirm.stop"), message: t(scopeKind === "project" ? "collaboration.share.confirm.stopMessageProject" : "collaboration.share.confirm.stopMessage"), confirmLabel: t("collaboration.share.confirm.stopConfirm"), danger: true },
      { kind: "stopSharing" },
    );
  }

  /** Asks before revoking a code, then revokes it only while the surface still lists it for the same scope. */
  async function revokeCode(code: ScopeCode): Promise<void> {
    const target = options.scope();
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
    options.onClose();
    launcher.open("contacts", { contactsTab: "invitations" });
  }

  /**
   * Whether the delivery line has what it needs to show at once.
   *
   * @param authoritySettled Whether the read of the viewer's own devices answered.
   */
  function deliverySettled(authoritySettled: boolean): boolean {
    return !view?.sharedWithOthers || access?.delivery === undefined || !access.isOwner || authoritySettled;
  }

  /** Sends the person to Sent invitations, where a code someone used is approved or declined. */
  function reviewSent(): void {
    invitations.showDirection("sent");
    openInvitations();
  }

  return {
    /** The sharing store, for reads the surface passes on as they are. */
    sharing,
    scopeCodes,
    desktopActions,
    get editor() { return editor; },
    set editor(next: RowEditorState) { editor = next; },
    get flow() { return flow; },
    get access() { return access; },
    get view() { return view; },
    /** Whether nobody else can reach the scope yet, so the first invite or code shares it. */
    get isPrivate() { return isPrivate; },
    get shareBlock() { return shareBlock; },
    /** Whether this device never shares, so the surface hides its sharing controls instead of failing. */
    get hidden() { return hidden; },
    get localName() { return localName; },
    /** Whether the invite actions show; they also show while the access is read, so they never appear late. */
    get offersInvite() { return offersInvite; },
    get inviteDisabled() { return sharing.blocked || !canStartInvite; },
    /** How the scope's changes travel to other people; undefined while nobody else has or awaits access. */
    get delivery() { return view?.sharedWithOthers ? access?.delivery : undefined; },
    /** The people with an open ownership offer. */
    get sentOffers() { return sentOffers; },
    /** People with access first, then people still joining or invited, then ended access, in one list. */
    get rows() { return rows; },
    get codesState() { return codesState; },
    /** Whether open codes show as rows below the people; a failed read of them shows in the same place. */
    get showCodes() { return showCodes; },
    /** Whether a member change asked for here waits for the scope's anchor on another computer. */
    get changesWait() { return view !== null && memberChangesWait(view); },
    /** Bumped each time a change that waits for the anchor is asked for, so the line that says so flashes. */
    get changesFlash() { return changesFlash; },
    /** Whether the last failure needs the invitations mailbox to be set up first. */
    get needsMailbox() { return failure?.error.code === "no_mailbox"; },
    errorText,
    isPending,
    failureAt,
    rowName,
    rowFullName,
    submit,
    startInvite,
    addPeople,
    generateCode,
    rowAction,
    stopSharing,
    revokeCode,
    openInvitations,
    deliverySettled,
    reviewSent,
  };
}

export type ScopeSharing = ReturnType<typeof createScopeSharing>;
