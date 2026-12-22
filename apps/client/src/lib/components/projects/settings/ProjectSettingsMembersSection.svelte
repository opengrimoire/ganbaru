<script lang="ts">
  import { untrack } from "svelte";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import { loadScopeAccess, type ScopeAccess } from "$lib/api/collaboration";
  import type { ParticipantSelection } from "$lib/components/contacts/model";
  import MemberList from "$lib/components/contacts/MemberList.svelte";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import type { DeliverySubject } from "$lib/components/invitations/connectivity";
  import { listedPersonKeys, projectGuests, readOnlyRow, type AccessRow, type GuestRow } from "$lib/components/sharing/access-list";
  import EarlierShareList from "$lib/components/sharing/EarlierShareList.svelte";
  import { rowEditorFor, withRowEditor } from "$lib/components/sharing/row-editor";
  import { createScopeSharing } from "$lib/components/sharing/scope-sharing.svelte";
  import ShareAccessRow from "$lib/components/sharing/ShareAccessRow.svelte";
  import ShareCodesFooter from "$lib/components/sharing/ShareCodesFooter.svelte";
  import ShareFirstShare from "$lib/components/sharing/ShareFirstShare.svelte";
  import ShareLapsedChanges from "$lib/components/sharing/ShareLapsedChanges.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import SharePlaceNotice from "$lib/components/sharing/SharePlaceNotice.svelte";
  import { earlierShareKey } from "$lib/components/sharing/sharing-flow";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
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
  const people = getProjectPeople();
  const share = createScopeSharing({
    scope: () => ({ kind: "project", rootKey: projectId }),
    title: () => projectName,
    onClose: () => onClose(),
    onScopeClosed: (closed) => people.reload(closed.rootKey),
  });
  const { sharing, desktopActions } = share;

  let pickerOpen = $state(false);
  let addButton = $state<HTMLButtonElement | null>(null);

  const flow = $derived(share.flow);
  const access = $derived(share.access);
  const view = $derived(share.view);
  const inviting = $derived(share.isPending({ kind: "invite" }));

  $effect(() => { changesWait = share.changesWait; });
  $effect(() => { changesFlash = share.changesFlash; });
  $effect(() => {
    delivery = access === null || share.hidden ? null : { delivery: access.sharing === "shared" ? access.delivery : undefined, isOwner: access.isOwner };
  });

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
    ...share.rows.map((row): MemberListRow => ({ kind: "access", row })),
    ...(access?.sharing === "shared" && guests !== null ? guests.map((guest): MemberListRow => ({ kind: "guest", guest })) : []),
  ]);

  function listRowKey(entry: MemberListRow): string {
    return entry.kind === "access" ? entry.row.key : `guest:${entry.guest.personKey}`;
  }

  function listRowName(entry: MemberListRow): string {
    return entry.kind === "access" ? share.rowName(entry.row) : guestName(entry.guest);
  }

  function retryGuests(): Promise<boolean> {
    return shownGuestsRead.phase === "idle" ? Promise.resolve(false) : loadGuests(shownGuestsRead.projectId, shownGuestsRead.project);
  }

  function guestName(guest: GuestRow): string {
    if (guest.isSelf) return share.localName;
    return guest.name ?? t("collaboration.share.unknownPerson");
  }

  function addPeople(selection: ParticipantSelection): void {
    pickerOpen = false;
    void share.addPeople(selection);
  }
</script>

<section class="flex flex-col gap-2" hidden={share.hidden} aria-busy={sharing.busy} data-project-members>
  <div class="flex min-w-0 items-center gap-1">
    <div class="min-w-0 flex-1">
      <ProjectSettingsSectionHeading label={t("projects.settings.members.heading")} />
    </div>
    {#if share.canStartInvite && view !== null}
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
    {#if !share.hidden}
      <Notice message={share.errorText(flow.error.code)} onRetry={sharing.canRetry ? () => sharing.retry() : undefined} retryLabel={t("collaboration.share.retry")} copy={false} />
    {/if}
  {:else if view !== null && access !== null}
    {#if desktopActions && share.isPrivate && share.shareBlock === null && share.summaryRead !== null && share.choice !== null}
      <ShareFirstShare
        summary={share.summaryRead}
        project
        choice={share.choice}
        membership={sharing.membership}
        kept={sharing.keepSeparate}
        disabled={sharing.blocked}
        onChooseMembership={(membership) => sharing.chooseMembership(membership)}
        onKeepSeparate={(earlier, separate) => sharing.setKeepSeparate(earlier, separate)}
        onRetrySummary={() => sharing.retrySummary()}
      />
    {/if}

    {#if access.sharing === "pending"}
      {#if flow.phase === "ready" && flow.result.kind === "finishStalled"}
        <Notice message={t("collaboration.share.finishStalled")} onRetry={() => sharing.retry()} retryLabel={t("collaboration.share.retry")} copy={false} />
      {:else if share.failureAt({ kind: "finish" }) === null}
        <Loading layout="inline" delay={0} label={t("collaboration.share.finishing")} showLabel />
      {/if}
      <SharePlaceNotice {share} place={{ kind: "finish" }} />
    {:else if share.shareBlock !== null}
      <p class="px-1 text-panel-detail text-muted-foreground">{t(`collaboration.share.block.${share.shareBlock}`)}</p>
    {:else if !desktopActions && share.isPrivate}
      <p class="px-1 text-panel-detail text-muted-foreground">{t("collaboration.share.desktopOnly")}</p>
    {:else if desktopActions && view.canInvite && !view.anchoredHere}
      <p class="px-1 text-panel-detail text-muted-foreground">{t("collaboration.share.anchoredElsewhere")}</p>
    {/if}
    <SharePlaceNotice {share} place={{ kind: "invite" }} />

    <ShareLapsedChanges {share} />
    <SharePlaceNotice {share} place={{ kind: "list" }} />
    {#snippet memberRow(entry: MemberListRow)}
      {#if entry.kind === "access"}
        {@const row = entry.row}
        <ShareAccessRow
          row={desktopActions ? row : readOnlyRow(row)}
          displayName={share.rowName(row)}
          fullName={share.rowFullName(row)}
          grantableLevels={view.grantableLevels}
          ownAccessEndsAt={view.ownAccessEndsAt}
          anchoredHere={view.anchoredHere}
          ownershipOffered={share.sentOffers.has(row.personKey)}
          disabled={sharing.blocked}
          pending={share.isPending({ kind: "row", key: row.key })}
          failure={share.failureAt({ kind: "row", key: row.key })}
          editor={rowEditorFor(share.editor, row.key)}
          onEditorChange={(next) => { share.editor = withRowEditor(row.key, next); }}
          onAction={(action) => share.rowAction(row, action)}
        />
      {:else}
        {@const guest = entry.guest}
        {@const name = guestName(guest)}
        <MemberRow {name} detail={t("projects.settings.members.guestItems", formatList(localization.locale, guest.items))} stacked>
          {#snippet avatar()}<SharePersonAvatar personKey={guest.personKey} {name} hue={guest.hue} isSelf={guest.isSelf} size={AVATAR_SIZE} />{/snippet}
        </MemberRow>
      {/if}
    {/snippet}
    {#snippet listFooter()}<ShareCodesFooter {share} />{/snippet}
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
        failureFor={(key) => share.failureAt({ kind: "row", key: `earlier:${key}` })}
        onAdopt={desktopActions && view.anchoredHere ? (earlier) => void share.submit({ kind: "adoptEarlier", share: earlier }) : undefined}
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
