<script lang="ts" module>
  import type { Snippet } from "svelte";

  /** What the section hands the rail to render one private channel with the regular channel row. */
  export interface PrivateChannelRowArgs {
    channelId: string;
    /** The setup state and setup actions, shown at the row's end. */
    extra: Snippet;
    /** The rail's private row, for a channel the Chat store does not list yet. */
    fallback: Snippet;
  }

  /** One entry of a private row's actions menu. */
  export interface PrivateRowAction {
    kind: "discard" | "dismiss" | "block" | "unblock";
    label: string;
    run: () => void;
  }

  /** What the section hands the rail to render a direct conversation or a pending start with the channel row look. */
  export interface PrivateRowArgs {
    kind: "channel" | "direct";
    title: string;
    /** The conversation the row shows, or the pending start, named in its data attribute. */
    conversationId: string | null;
    startId: string | null;
    selected: boolean;
    unreadCount: number;
    blocked: boolean;
    /** The setup state and recovery buttons shown before the actions button. */
    extra: Snippet | null;
    /** Opens the row's timeline; a pending start has none yet. */
    onOpen: (() => void) | null;
    actions: PrivateRowAction[];
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import Trash from "@lucide/svelte/icons/trash";
  import UserRound from "@lucide/svelte/icons/user-round";
  import {
    discardPrivateConversation,
    discardPrivateStart,
    finishPrivateConversation,
    normalizeCollaborationError,
    openDirectConversation,
    retryPrivateStart,
    startDirectConversation,
    type CollaborationErrorCode,
  } from "$lib/api/collaboration";
  import { normalizeContactsError, type ContactsErrorCode } from "$lib/api/contacts";
  import {
    directConversationStanding,
    directPartnerBlocked,
    directPartnerKey,
    listedNames,
    notAddedGroups,
    privateCandidates,
    privateConversationRows,
    privateStartRows,
    startsOnLinkedDesktop,
    type PrivateConversationRow,
    type PrivatePersonLabel,
    type PrivateSetupReport,
  } from "$lib/chat/private-conversations";
  import { contactsMutationErrorKey } from "$lib/contacts/presentation";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { isolateText } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import type { ChatDirectConversationTarget } from "$lib/stores/chat.svelte";

  let {
    part,
    projectId,
    selectedChannelId,
    selectedDirectConversationId = null,
    collapsed = false,
    pickerOpen = $bindable(false),
    unavailableId,
    setupReport = null,
    onSetupReportUsed,
    channelRow,
    privateRow,
    onOpenChannel,
    onOpenDirect,
    onDiscarded,
  }: {
    /**
     * Which conversations this instance lists: private channels and their starts among the channels, or direct
     * conversations with their starts, the person picker, and the read's loading and failure states.
     */
    part: "channels" | "direct";
    projectId: string;
    selectedChannelId: string | null;
    /** The direct conversation the Chat timeline shows, if any. */
    selectedDirectConversationId?: string | null;
    /** Whether the section heading above this list is collapsed, which keeps only the picker. */
    collapsed?: boolean;
    /** Whether the person picker for a new direct conversation is open. */
    pickerOpen?: boolean;
    /** The id the reason this device cannot start a direct conversation takes, so the heading's button can name it. */
    unavailableId?: string;
    /** Who the last private channel the setup dialog created left out, named next to its row. */
    setupReport?: PrivateSetupReport | null;
    /** Reports that the section took `setupReport`, so a later mount never shows it again. */
    onSetupReportUsed?: () => void;
    /**
     * Renders a private channel with the regular channel row's features, given its setup state and actions to show
     * at its end, and the rail's private row to fall back on when the channel is not listed yet.
     */
    channelRow?: Snippet<[PrivateChannelRowArgs]>;
    /** Renders a direct conversation or a pending start with the channel row look and an actions menu. */
    privateRow: Snippet<[PrivateRowArgs]>;
    /** Opens a private channel's timeline. */
    onOpenChannel: (channelId: string) => void;
    /** Opens a direct conversation in the Chat timeline. */
    onOpenDirect: (target: ChatDirectConversationTarget) => void;
    /** Reports a discarded conversation and its channel, if any, so a timeline showing it moves elsewhere. */
    onDiscarded: (conversationId: string, channelId: string | null) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const projectPeople = getProjectPeople();
  const contacts = getContacts();
  const privateConversations = getPrivateConversations();
  /** The people this person blocked, whom no private conversation lists. */
  const blockedKeys = $derived(new Set(contacts.blocked.map((contact) => contact.publicKey)));

  /** One setup step this person started, keyed by what it acts on so a failure shows next to it with its retry. */
  type StepTarget =
    | { kind: "finish"; conversationId: string }
    | { kind: "discard"; conversationId: string; channelId: string | null }
    | { kind: "direct"; personKey: string; name: string }
    | { kind: "retry_start"; startId: string }
    | { kind: "discard_start"; startId: string };
  type Step =
    | { phase: "idle" }
    | { phase: "running"; target: StepTarget }
    | { phase: "failed"; target: StepTarget; code: CollaborationErrorCode };
  /** Blocking or unblocking the other person of a direct conversation from its row. */
  type BlockStep =
    | { phase: "idle" }
    | { phase: "confirming"; conversationId: string; personKey: string; name: string }
    | { phase: "saving"; conversationId: string }
    | { phase: "failed"; conversationId: string; code: ContactsErrorCode };

  let step = $state.raw<Step>({ phase: "idle" });
  let blockStep = $state.raw<BlockStep>({ phase: "idle" });
  /** The people the last setup step left out and why it stopped short, per conversation, so the row names both. */
  let leftOut = $state.raw<Record<string, Omit<PrivateSetupReport, "conversationId">>>({});
  let discardCandidate = $state.raw<PrivateConversationRow | null>(null);

  const read = $derived(privateConversations.read(projectId));
  const view = $derived(privateConversationsView(read));
  const kind = $derived(part === "channels" ? "channel" : "direct");
  const rows = $derived(view
    ? privateConversationRows(view, t("collaboration.privateChat.unknownPerson"), localization.locale)
      .filter((row) => row.conversation.kind === kind)
    : []);
  const startRows = $derived(view
    ? privateStartRows(view, t("collaboration.privateChat.unknownPerson")).filter((row) => row.start.kind === kind)
    : []);
  const canStart = $derived(view !== null && view.projectShared && view.block === null);
  /** Why this device cannot start a private conversation here, shown in place of the entry it disables. */
  const unavailable = $derived.by((): string | null => {
    if (read.phase === "failed" && read.code === "desktop_only") return t("collaboration.share.block.desktop_only");
    if (view === null) return null;
    if (!view.projectShared) return t("collaboration.privateChat.notShared");
    return view.block === null ? null : t(`collaboration.share.block.${view.block}`);
  });
  /** A device that never holds private conversations has nothing to retry, only the reason. */
  const desktopOnly = $derived(read.phase === "failed" && read.code === "desktop_only");
  /** How many names a "not added" line lists before it counts the rest. */
  const LISTED_NAMES = 3;
  const peopleRead = $derived(projectPeople.read(projectId));
  const candidates = $derived(
    peopleRead.phase === "loaded"
      ? privateCandidates(peopleRead.access.members, t("collaboration.privateChat.unknownPerson"), localization.locale, blockedKeys)
      : [],
  );

  function reload(): void {
    privateConversations.reload(projectId);
  }

  // A project change drops the steps, reports, and picker of the project shown before.
  let shownProjectId: string | null = null;
  $effect(() => {
    const target = projectId;
    const previous = shownProjectId;
    shownProjectId = target;
    untrack(() => {
      if (previous !== null && previous !== target) {
        step = { phase: "idle" };
        blockStep = { phase: "idle" };
        leftOut = {};
        if (part === "direct") pickerOpen = false;
      }
      privateConversations.ensure(target);
    });
  });

  $effect(() => {
    if (part === "direct") void contacts.ensureLoaded().catch(() => undefined);
  });

  // Blocking or unblocking someone changes whether their direct conversation counts unread messages, so the list is read again.
  let shownBlocked: string | null = null;
  $effect(() => {
    if (part !== "direct") return;
    const signature = [...blockedKeys].sort().join(",");
    const previous = shownBlocked;
    shownBlocked = signature;
    if (previous !== null && previous !== signature) untrack(reload);
  });

  // Leaving a direct conversation rereads the list, so its count reflects the reading done while it was open.
  let shownDirectConversationId: string | null = null;
  $effect(() => {
    if (part !== "direct") return;
    const shown = selectedDirectConversationId;
    const previous = shownDirectConversationId;
    shownDirectConversationId = shown;
    if (previous !== null && previous !== shown) untrack(reload);
  });

  $effect(() => {
    const report = setupReport;
    if (!report) return;
    untrack(() => {
      keepReport(report);
      onSetupReportUsed?.();
    });
  });

  function keepReport(report: PrivateSetupReport): void {
    leftOut = { ...leftOut, [report.conversationId]: { notAdded: report.notAdded, stopped: report.stopped } };
  }

  $effect(() => {
    if (part === "direct" && pickerOpen) projectPeople.ensure(projectId);
  });

  /** What a step acts on, so two targets on the same conversation, person, or start compare equal. */
  function targetKey(target: StepTarget): string {
    switch (target.kind) {
      case "finish":
      case "discard": return `${target.kind}:${target.conversationId}`;
      case "direct": return `direct:${target.personKey}`;
      case "retry_start":
      case "discard_start": return `start:${target.startId}`;
    }
  }

  function runningOn(target: StepTarget): boolean {
    return step.phase === "running" && targetKey(step.target) === targetKey(target);
  }

  function failureOn(conversationId: string): CollaborationErrorCode | null {
    if (step.phase !== "failed" || (step.target.kind !== "finish" && step.target.kind !== "discard")) return null;
    return step.target.conversationId === conversationId ? step.code : null;
  }

  function startFailureOn(startId: string): CollaborationErrorCode | null {
    if (step.phase !== "failed" || (step.target.kind !== "retry_start" && step.target.kind !== "discard_start")) return null;
    return step.target.startId === startId ? step.code : null;
  }

  /** Opens the direct conversation with a person, or asks a linked computer to start it where this device cannot. */
  async function openDirect(owner: string, target: { personKey: string; name: string }): Promise<void> {
    if (view !== null && startsOnLinkedDesktop(view)) {
      const answer = await startDirectConversation(owner, target.personKey);
      if (owner !== projectId) return;
      pickerOpen = false;
      if (answer.kind === "opened") {
        const row = rows.find((entry) => entry.conversation.conversationId === answer.conversationId);
        onOpenDirect({
          conversationId: answer.conversationId,
          projectId: owner,
          title: row?.title ?? target.name,
          standing: row
            ? directConversationStanding(row)
            : { state: "active", partnerAdmitted: true, canFinish: false, partnerLeft: false, partnerKey: target.personKey },
        });
      }
      return;
    }
    const settled = await openDirectConversation(owner, target.personKey);
    if (owner !== projectId) return;
    keepReport(settled);
    pickerOpen = false;
    onOpenDirect({
      conversationId: settled.conversationId,
      projectId: owner,
      title: target.name,
      standing: { state: settled.state, partnerAdmitted: settled.notAdded.length === 0, canFinish: false, partnerLeft: false, partnerKey: target.personKey },
    });
  }

  /** Runs one setup step unless another is running, so two steps never race over the same setup. */
  async function run(target: StepTarget): Promise<boolean> {
    if (step.phase === "running") return false;
    const owner = projectId;
    step = { phase: "running", target };
    try {
      if (target.kind === "finish") {
        const settled = await finishPrivateConversation(owner, target.conversationId);
        if (owner === projectId) keepReport(settled);
      } else if (target.kind === "discard") {
        await discardPrivateConversation(owner, target.conversationId);
        onDiscarded(target.conversationId, target.channelId);
      } else if (target.kind === "direct") {
        await openDirect(owner, target);
      } else if (target.kind === "retry_start") {
        await retryPrivateStart(owner, target.startId);
      } else {
        await discardPrivateStart(owner, target.startId);
      }
      if (owner === projectId) step = { phase: "idle" };
      return true;
    } catch (error: unknown) {
      if (owner === projectId) step = { phase: "failed", target, code: normalizeCollaborationError(error).code };
      return false;
    }
  }

  function retryStep(): Promise<boolean> {
    return step.phase === "failed" ? run(step.target) : Promise.resolve(true);
  }

  function errorText(code: CollaborationErrorCode): string {
    return t(`collaboration.share.error.${code}`);
  }

  function confirmDiscard(): void {
    const candidate = discardCandidate;
    discardCandidate = null;
    if (candidate) void run({ kind: "discard", conversationId: candidate.conversation.conversationId, channelId: candidate.conversation.channelId });
  }

  /** Blocks the person the confirmed direct conversation is with. */
  async function confirmBlock(): Promise<void> {
    if (blockStep.phase !== "confirming") return;
    const { conversationId, personKey } = blockStep;
    blockStep = { phase: "saving", conversationId };
    try {
      await contacts.block(personKey);
      blockStep = { phase: "idle" };
    } catch (error: unknown) {
      blockStep = { phase: "failed", conversationId, code: normalizeContactsError(error).code };
    }
  }

  /** Unblocks the person a direct conversation is with. */
  async function unblock(conversationId: string, personKey: string): Promise<void> {
    const contact = contacts.blocked.find((entry) => entry.publicKey === personKey);
    if (!contact || blockStep.phase === "saving") return;
    blockStep = { phase: "saving", conversationId };
    try {
      await contacts.unblock({ id: contact.id, expectedRevision: contact.revision });
      blockStep = { phase: "idle" };
    } catch (error: unknown) {
      blockStep = { phase: "failed", conversationId, code: normalizeContactsError(error).code };
    }
  }

  function names(people: readonly PrivatePersonLabel[]): string {
    return listedNames(people, LISTED_NAMES, (count) => t("collaboration.privateChat.moreNames", count), localization.locale);
  }

  /** Who the last step left out of a row, one line per reason, naming only people the row still lists as waiting. */
  function reasonLines(row: PrivateConversationRow): string[] {
    return notAddedGroups(leftOut[row.conversation.conversationId]?.notAdded ?? [], row.waiting).map((group) =>
      t("collaboration.privateChat.notAddedFor", names(group.people), t(`collaboration.privateChat.notAddedReason.${group.reason}`)));
  }

  /** Why the last setup step stopped short for a row, unless a newer step on it failed and says so itself. */
  function stoppedOn(conversationId: string): CollaborationErrorCode | null {
    return failureOn(conversationId) === null ? (leftOut[conversationId]?.stopped ?? null) : null;
  }

  function stateLabel(row: PrivateConversationRow): string | null {
    if (row.conversation.state === "active") return null;
    return t(`collaboration.privateChat.state.${row.conversation.state}`);
  }

  /** The actions menu of a direct conversation's row: discarding what nobody else saw, and blocking its person. */
  function directActions(row: PrivateConversationRow): PrivateRowAction[] {
    const conversation = row.conversation;
    const actions: PrivateRowAction[] = [];
    const partner = directPartnerKey(conversation);
    if (partner !== null && blockStep.phase !== "saving") {
      if (directPartnerBlocked(conversation, blockedKeys)) {
        actions.push({ kind: "unblock", label: t("chat.organization.unblockPerson"), run: () => void unblock(conversation.conversationId, partner) });
      } else {
        actions.push({
          kind: "block",
          label: t("chat.organization.blockPerson"),
          run: () => { blockStep = { phase: "confirming", conversationId: conversation.conversationId, personKey: partner, name: row.title }; },
        });
      }
    }
    if (row.canDiscard && step.phase !== "running") {
      actions.push({ kind: "discard", label: t("collaboration.privateChat.discard"), run: () => { discardCandidate = row; } });
    }
    return actions;
  }
</script>

{#snippet details(row: PrivateConversationRow)}
  {@const conversation = row.conversation}
  {@const finishTarget = { kind: "finish" as const, conversationId: conversation.conversationId }}
  {@const failure = failureOn(conversation.conversationId)}
  {@const stopped = stoppedOn(conversation.conversationId)}
  {@const reasons = reasonLines(row)}
  {#if conversation.state === "held"}
    <p class="private-detail">{t("collaboration.privateChat.heldHint")}</p>
  {/if}
  {#if row.waiting.length > 0}
    <p class="private-detail" title={row.waiting.map((person) => person.name).join(", ")}>{t("collaboration.privateChat.notAddedNames", row.waiting.length, names(row.waiting))}</p>
    {#each reasons as reason (reason)}<p class="private-detail">{reason}</p>{/each}
  {/if}
  {#if failure !== null}
    <Notice class="text-panel-detail" title={t("collaboration.privateChat.actionFailed")} message={errorText(failure)} onRetry={retryStep} retryLabel={t("collaboration.privateChat.retry")} />
  {:else if stopped !== null}
    <Notice class="text-panel-detail" title={t("collaboration.privateChat.actionFailed")} message={errorText(stopped)} onRetry={row.canFinish ? () => void run(finishTarget) : undefined} retryLabel={t("collaboration.privateChat.retry")} />
  {/if}
{/snippet}

{#snippet conversationRows()}
  {#each rows as row (row.conversation.conversationId)}
    {@const conversation = row.conversation}
    {@const finishTarget = { kind: "finish" as const, conversationId: conversation.conversationId }}
    {@const label = stateLabel(row)}
    {@const selected = conversation.channelId !== null
      ? conversation.channelId === selectedChannelId
      : conversation.conversationId === selectedDirectConversationId}
    {#snippet stateAndActions()}
      {#if label}<span class="private-state" title={conversation.state === "held" ? t("collaboration.privateChat.heldHint") : undefined}>{label}</span>{/if}
      {#if row.canFinish}
        <button type="button" class="explorer-icon" aria-label={`${t("collaboration.privateChat.resume")}: ${row.title}`} aria-busy={runningOn(finishTarget)} data-app-tooltip={t("collaboration.privateChat.resume")} disabled={step.phase === "running"} onclick={(event) => { event.stopPropagation(); void run(finishTarget); }}>
          {#if runningOn(finishTarget)}<LoaderCircle size={14} class="animate-spin" />{:else}<RotateCw size={14} />{/if}
        </button>
      {/if}
      {#if part === "channels" && row.canDiscard}
        <button type="button" class="explorer-icon" aria-label={`${t("collaboration.privateChat.discard")}: ${row.title}`} data-app-tooltip={t("collaboration.privateChat.discard")} disabled={step.phase === "running"} onclick={(event) => { event.stopPropagation(); discardCandidate = row; }}><Trash size={14} /></button>
      {/if}
    {/snippet}
    {#snippet ownRow()}
      {@const channelId = conversation.channelId}
      {@render privateRow({
        kind,
        title: row.title,
        conversationId: conversation.conversationId,
        startId: null,
        selected,
        unreadCount: selected ? 0 : conversation.unreadCount,
        blocked: directPartnerBlocked(conversation, blockedKeys),
        extra: label !== null || row.canFinish || (part === "channels" && row.canDiscard) ? stateAndActions : null,
        onOpen: channelId !== null
          ? () => onOpenChannel(channelId)
          : () => onOpenDirect({ conversationId: conversation.conversationId, projectId, title: row.title, standing: directConversationStanding(row) }),
        actions: part === "direct" ? directActions(row) : [],
      })}
    {/snippet}
    <div class="private-entry">
      {#if conversation.channelId !== null && channelRow}
        {@render channelRow({ channelId: conversation.channelId, extra: stateAndActions, fallback: ownRow })}
      {:else}
        {@render ownRow()}
      {/if}
      {@render details(row)}
      {#if blockStep.phase === "failed" && blockStep.conversationId === conversation.conversationId}
        <Notice class="text-panel-detail" title={t("collaboration.privateChat.actionFailed")} message={t(`contacts.list.error.${contactsMutationErrorKey(blockStep.code)}`)} />
      {/if}
    </div>
  {/each}
  {#each startRows as row (row.start.startId)}
    {@const startId = row.start.startId}
    {@const retryTarget = { kind: "retry_start" as const, startId }}
    {@const discardTarget = { kind: "discard_start" as const, startId }}
    {@const stepFailure = startFailureOn(startId)}
    {#snippet startState()}
      {#if row.start.founded}
        <span class="private-state">{t("collaboration.privateChat.created")}</span>
      {:else if row.start.failure === null}
        <span class="private-state">{t("collaboration.privateChat.starting")}</span>
      {/if}
      {#if row.start.founded || row.start.failure !== null}
        <button type="button" class="explorer-icon" aria-label={`${t("collaboration.privateChat.retry")}: ${row.title}`} aria-busy={runningOn(retryTarget)} data-app-tooltip={t("collaboration.privateChat.retry")} disabled={step.phase === "running"} onclick={() => void run(retryTarget)}>
          {#if runningOn(retryTarget)}<LoaderCircle size={14} class="animate-spin" />{:else}<RotateCw size={14} />{/if}
        </button>
      {/if}
    {/snippet}
    <div class="private-entry">
      {@render privateRow({
        kind,
        title: row.title,
        conversationId: null,
        startId,
        selected: false,
        unreadCount: 0,
        blocked: false,
        extra: startState,
        onOpen: null,
        actions: step.phase === "running" ? [] : [row.start.founded
          ? { kind: "dismiss", label: t("collaboration.privateChat.dismiss"), run: () => void run(discardTarget) }
          : { kind: "discard", label: t("collaboration.privateChat.discard"), run: () => void run(discardTarget) }],
      })}
      {#if row.start.failure !== null}
        <p class="private-detail" role="alert">{t(`collaboration.privateChat.startFailure.${row.start.failure}`)}</p>
      {/if}
      {#if stepFailure !== null}
        <Notice class="text-panel-detail" title={t("collaboration.privateChat.actionFailed")} message={errorText(stepFailure)} onRetry={retryStep} retryLabel={t("collaboration.privateChat.retry")} />
      {/if}
    </div>
  {/each}
{/snippet}

{#if part === "channels"}
  {@render conversationRows()}
{:else}
  {#if unavailable}
    <p id={unavailableId} class="private-detail">{unavailable}</p>
  {/if}
  {#if pickerOpen && canStart}
    <div class="private-picker" role="group" aria-label={t("collaboration.privateChat.openDirect")}>
      {#if peopleRead.phase === "failed"}
        <Notice class="text-panel-detail" message={t("collaboration.privateChat.membersFailed")} onRetry={() => projectPeople.reload(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
      {:else if peopleRead.phase !== "loaded"}
        <Loading layout="rows" rows={2} label={t("collaboration.privateChat.loadingMembers")} />
      {:else if candidates.length === 0}
        <p class="private-muted">{t("collaboration.privateChat.noCandidates")}</p>
      {:else}
        {#each candidates as person (person.personKey)}
          {@const target = { kind: "direct" as const, personKey: person.personKey, name: person.name }}
          <button type="button" class="menu-item" disabled={step.phase === "running"} onclick={() => void run(target)}>
            {#if runningOn(target)}<LoaderCircle size={14} class="animate-spin" />{:else}<UserRound size={14} />{/if}
            <span class="min-w-0 truncate">{person.name}</span>
          </button>
        {/each}
      {/if}
      {#if step.phase === "failed" && step.target.kind === "direct"}
        <Notice class="text-panel-detail" title={t("collaboration.privateChat.actionFailed")} message={errorText(step.code)} onRetry={retryStep} retryLabel={t("collaboration.privateChat.retry")} />
      {/if}
    </div>
  {/if}
  {#if !collapsed}
    {#if read.phase === "failed" && !desktopOnly}
      <Notice class="text-panel-detail" title={t("collaboration.privateChat.loadFailed")} message={errorText(read.code)} onRetry={reload} retryLabel={t("collaboration.privateChat.retry")} />
    {:else if read.phase === "loading" && read.previous === null}
      <Loading layout="rows" rows={2} label={t("collaboration.privateChat.loading")} />
    {:else}
      {@render conversationRows()}
    {/if}
  {/if}
{/if}

{#if discardCandidate}
  <ConfirmDialog
    title={t("collaboration.privateChat.discardTitle", discardCandidate.title)}
    message={t("collaboration.privateChat.discardMessage")}
    confirmLabel={t("collaboration.privateChat.discard")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirmDiscard}
    onCancel={() => { discardCandidate = null; }}
  />
{/if}

{#if blockStep.phase === "confirming"}
  <ConfirmDialog
    title={t("contacts.list.blockTitle")}
    message={t("chat.organization.blockPersonMessage", isolateText(blockStep.name))}
    confirmLabel={t("chat.organization.blockPerson")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void confirmBlock()}
    onCancel={() => { blockStep = { phase: "idle" }; }}
  />
{/if}

<style>
  .private-picker { display: grid; gap: 0.125rem; margin-block: 0.125rem 0.375rem; }
  .private-muted { padding: var(--explorer-row-padding) 0.5rem; color: var(--muted-foreground); font-size: var(--panel-detail-font-size); }
  .private-state { flex: 0 1 auto; min-width: 0; overflow: hidden; color: var(--muted-foreground); font-size: calc(0.68rem * var(--type-scale)); text-overflow: ellipsis; white-space: nowrap; }
  .private-detail { overflow-wrap: anywhere; padding-inline: 2rem 0.5rem; color: var(--muted-foreground); font-size: calc(0.68rem * var(--type-scale)); line-height: 1.4; }
</style>
