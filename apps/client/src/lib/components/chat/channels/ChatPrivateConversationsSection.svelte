<script lang="ts" module>
  import type { Snippet } from "svelte";

  /** What the section hands the rail to render one private channel with the regular channel row. */
  export interface PrivateChannelRowArgs {
    channelId: string;
    /** The setup state and setup actions, shown at the row's end. */
    extra: Snippet;
    /** The section's own row, for a channel the Chat store does not list yet. */
    fallback: Snippet;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import Ban from "@lucide/svelte/icons/ban";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Lock from "@lucide/svelte/icons/lock";
  import MessageSquarePlus from "@lucide/svelte/icons/message-square-plus";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import Trash from "@lucide/svelte/icons/trash";
  import UserRound from "@lucide/svelte/icons/user-round";
  import X from "@lucide/svelte/icons/x";
  import {
    discardPrivateConversation,
    discardPrivateStart,
    finishPrivateConversation,
    listPrivateConversations,
    normalizeCollaborationError,
    onCollaborationChanged,
    openDirectConversation,
    retryPrivateStart,
    startDirectConversation,
    type CollaborationErrorCode,
    type PrivateConversations,
  } from "$lib/api/collaboration";
  import {
    directConversationStanding,
    directPartnerBlocked,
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
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { listenSyncApplied } from "$lib/api/sync";
  import { CHAT_SYNC_TABLES } from "$lib/chat/sync-presentation";
  import type { ChatDirectConversationTarget } from "$lib/stores/chat.svelte";

  let {
    projectId,
    selectedChannelId,
    selectedDirectConversationId = null,
    setupReport = null,
    onSetupReportUsed,
    channelRow,
    onOpenChannel,
    onOpenDirect,
    onDiscarded,
  }: {
    projectId: string;
    selectedChannelId: string | null;
    /** The direct conversation the Chat timeline shows, if any. */
    selectedDirectConversationId?: string | null;
    /** Who the last private channel the setup dialog created left out, named next to its row. */
    setupReport?: PrivateSetupReport | null;
    /** Reports that the section took `setupReport`, so a later mount never shows it again. */
    onSetupReportUsed?: () => void;
    /**
     * Renders a private channel with the regular channel row's features, given its setup state and actions to show
     * at its end, and the section's own row to fall back on when the channel is not listed yet.
     */
    channelRow?: Snippet<[PrivateChannelRowArgs]>;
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
  /** The people this person blocked, whom no private conversation lists. */
  const blockedKeys = $derived(new Set(contacts.blocked.map((contact) => contact.publicKey)));

  /** The read of one project's private conversations, keyed by project and token so a late answer never lands on another. */
  type ListRead =
    | { phase: "loading"; projectId: string; token: number; previous: PrivateConversations | null }
    | { phase: "loaded"; projectId: string; view: PrivateConversations }
    | { phase: "failed"; projectId: string; code: CollaborationErrorCode };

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

  let read = $state.raw<ListRead | null>(null);
  let step = $state.raw<Step>({ phase: "idle" });
  /** The people the last setup step left out and why it stopped short, per conversation, so the row names both. */
  let leftOut = $state.raw<Record<string, Omit<PrivateSetupReport, "conversationId">>>({});
  let collapsed = $state(false);
  let directOpen = $state(false);
  let discardCandidate = $state.raw<PrivateConversationRow | null>(null);
  let nextToken = 0;

  const view = $derived(read?.phase === "loaded" ? read.view : read?.phase === "loading" ? read.previous : null);
  const rows = $derived(view ? privateConversationRows(view, t("collaboration.privateChat.unknownPerson"), localization.locale) : []);
  const startRows = $derived(view ? privateStartRows(view, t("collaboration.privateChat.unknownPerson")) : []);
  const canStart = $derived(view !== null && view.projectShared && view.block === null);
  /** Why this device cannot start a private conversation here, shown in place of the entry it disables. */
  const unavailable = $derived.by((): string | null => {
    if (read?.phase === "failed" && read.code === "desktop_only") return t("collaboration.share.block.desktop_only");
    if (view === null) return null;
    if (!view.projectShared) return t("collaboration.privateChat.notShared");
    return view.block === null ? null : t(`collaboration.share.block.${view.block}`);
  });
  /** A device that never holds private conversations has nothing to retry, only the reason. */
  const desktopOnly = $derived(read?.phase === "failed" && read.code === "desktop_only");
  const unavailableId = `private-unavailable-${crypto.randomUUID()}`;
  /** How many names a "not added" line lists before it counts the rest. */
  const LISTED_NAMES = 3;
  const peopleRead = $derived(projectPeople.read(projectId));
  const candidates = $derived(
    peopleRead.phase === "loaded"
      ? privateCandidates(peopleRead.access.members, t("collaboration.privateChat.unknownPerson"), localization.locale, blockedKeys)
      : [],
  );

  function load(target: string): void {
    const token = ++nextToken;
    const previous = read !== null && read.projectId === target && read.phase === "loaded" ? read.view
      : read !== null && read.projectId === target && read.phase === "loading" ? read.previous
      : null;
    read = { phase: "loading", projectId: target, token, previous };
    listPrivateConversations(target).then(
      (loaded) => {
        if (read?.phase === "loading" && read.token === token) read = { phase: "loaded", projectId: target, view: loaded };
      },
      (error: unknown) => {
        if (read?.phase === "loading" && read.token === token) {
          read = { phase: "failed", projectId: target, code: normalizeCollaborationError(error).code };
        }
      },
    );
  }

  $effect(() => {
    const target = projectId;
    step = { phase: "idle" };
    leftOut = {};
    directOpen = false;
    untrack(() => load(target));
  });

  $effect(() => {
    void contacts.ensureLoaded().catch(() => undefined);
  });

  // Blocking or unblocking someone changes whether their direct conversation counts unread messages, so the list is read again.
  let shownBlocked: string | null = null;
  $effect(() => {
    const signature = [...blockedKeys].sort().join(",");
    const previous = shownBlocked;
    shownBlocked = signature;
    if (previous !== null && previous !== signature) untrack(() => load(projectId));
  });

  // Leaving a direct conversation rereads the list, so its count reflects the reading done while it was open.
  let shownDirectConversationId: string | null = null;
  $effect(() => {
    const shown = selectedDirectConversationId;
    const previous = shownDirectConversationId;
    shownDirectConversationId = shown;
    if (previous !== null && previous !== shown) untrack(() => load(projectId));
  });

  $effect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    onCollaborationChanged(() => load(projectId)).then(
      (stop) => {
        if (disposed) stop();
        else unlisten = stop;
      },
      (error: unknown) => console.error("Listen for private conversation changes failed", error),
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  $effect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    listenSyncApplied((tables) => {
      if (tables.some((table) => CHAT_SYNC_TABLES.includes(table))) load(projectId);
    }).then(
      (stop) => {
        if (disposed) stop();
        else unlisten = stop;
      },
      (error: unknown) => console.error("Listen for synced private conversations failed", error),
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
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
    if (directOpen) projectPeople.ensure(projectId);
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
      directOpen = false;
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
    directOpen = false;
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
</script>

{#if read !== null}
  <section class="private-section" aria-label={t("collaboration.privateChat.section")}>
    <div class="private-heading">
      <button type="button" class="private-toggle" aria-expanded={!collapsed} onclick={() => { collapsed = !collapsed; }}>
        <span class="min-w-0 truncate">{t("collaboration.privateChat.section")}</span>
        {#if collapsed}<ChevronRight size={13} />{:else}<ChevronDown size={13} />{/if}
      </button>
      <button type="button" class="explorer-icon" aria-label={t("collaboration.privateChat.openDirect")} aria-describedby={unavailable ? unavailableId : undefined} data-app-tooltip={t("collaboration.privateChat.openDirect")} aria-expanded={canStart ? directOpen : undefined} disabled={!canStart} onclick={() => { directOpen = !directOpen; }}><MessageSquarePlus size={14} /></button>
    </div>
    {#if unavailable}
      <p id={unavailableId} class="private-detail">{unavailable}</p>
    {/if}

    {#if !collapsed}
      {#if directOpen && canStart}
        <div class="private-picker" role="group" aria-label={t("collaboration.privateChat.openDirect")}>
          {#if peopleRead.phase === "failed"}
            <Notice class="text-panel-detail" message={t("collaboration.privateChat.membersFailed")} onRetry={() => projectPeople.reload(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
          {:else if peopleRead.phase !== "loaded"}
            <Loading layout="rows" rows={2} label={t("collaboration.privateChat.loadingMembers")} />
          {:else if candidates.length === 0}
            <p class="private-row private-muted">{t("collaboration.privateChat.noCandidates")}</p>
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

      {#if read.phase === "failed" && !desktopOnly}
        <Notice class="text-panel-detail" title={t("collaboration.privateChat.loadFailed")} message={errorText(read.code)} onRetry={() => load(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
      {:else if read.phase === "loading" && read.previous === null}
        <Loading layout="rows" rows={2} label={t("collaboration.privateChat.loading")} />
      {:else}
        {#each rows as row (row.conversation.conversationId)}
          {@const conversation = row.conversation}
          {@const finishTarget = { kind: "finish" as const, conversationId: conversation.conversationId }}
          {@const label = stateLabel(row)}
          {@const failure = failureOn(conversation.conversationId)}
          {@const stopped = stoppedOn(conversation.conversationId)}
          {@const reasons = reasonLines(row)}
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
            {#if row.canDiscard}
              <button type="button" class="explorer-icon" aria-label={`${t("collaboration.privateChat.discard")}: ${row.title}`} data-app-tooltip={t("collaboration.privateChat.discard")} disabled={step.phase === "running"} onclick={(event) => { event.stopPropagation(); discardCandidate = row; }}><Trash size={14} /></button>
            {/if}
          {/snippet}
          {#snippet ownRow()}
            <div class="private-row-group explorer-row" class:explorer-selected={selected} role="group" aria-label={row.title} data-private-conversation-id={conversation.conversationId}>
              {#if conversation.channelId !== null}
                {@const channelId = conversation.channelId}
                <button type="button" class="private-row explorer-row-label" aria-current={selected ? "page" : undefined} onclick={() => onOpenChannel(channelId)}>
                  <Lock size={14} class="explorer-row-icon" aria-label={t("collaboration.privateChat.kind.channel")} />
                  <span class="min-w-0 flex-1 truncate">{row.title}</span>
                </button>
              {:else}
                <button type="button" class="private-row explorer-row-label" aria-current={selected ? "page" : undefined} onclick={() => onOpenDirect({ conversationId: conversation.conversationId, projectId, title: row.title, standing: directConversationStanding(row) })}>
                  <UserRound size={14} class="explorer-row-icon" aria-label={t("collaboration.privateChat.kind.direct")} />
                  <span class="min-w-0 flex-1 truncate">{row.title}</span>
                  {#if directPartnerBlocked(conversation, blockedKeys)}
                    <span class="blocked-mark" title={t("collaboration.privateChat.blocked")} data-direct-blocked><Ban size={12} aria-label={t("collaboration.privateChat.blocked")} /></span>
                  {:else if !selected && conversation.unreadCount > 0}<span class="unread-count" aria-label={t("chat.channels.unreadCount", conversation.unreadCount)} data-direct-unread>{conversation.unreadCount}</span>{/if}
                </button>
              {/if}
              <span class="explorer-row-trailing private-actions">{@render stateAndActions()}</span>
            </div>
          {/snippet}
          <div class="private-entry">
            {#if conversation.channelId !== null && channelRow}
              {@render channelRow({ channelId: conversation.channelId, extra: stateAndActions, fallback: ownRow })}
            {:else}
              {@render ownRow()}
            {/if}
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
          </div>
        {/each}
        {#each startRows as row (row.start.startId)}
          {@const startId = row.start.startId}
          {@const retryTarget = { kind: "retry_start" as const, startId }}
          {@const discardTarget = { kind: "discard_start" as const, startId }}
          {@const stepFailure = startFailureOn(startId)}
          <div class="private-entry">
            <div class="private-row-group explorer-row" role="group" aria-label={row.title} data-private-start-id={startId}>
              <span class="private-row explorer-row-label">
                {#if row.start.kind === "channel"}
                  <Lock size={14} class="explorer-row-icon" aria-label={t("collaboration.privateChat.kind.channel")} />
                {:else}
                  <UserRound size={14} class="explorer-row-icon" aria-label={t("collaboration.privateChat.kind.direct")} />
                {/if}
                <span class="min-w-0 flex-1 truncate">{row.title}</span>
              </span>
              <span class="explorer-row-trailing private-actions">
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
                {#if row.start.founded}
                  <button type="button" class="explorer-icon" aria-label={`${t("collaboration.privateChat.dismiss")}: ${row.title}`} aria-busy={runningOn(discardTarget)} data-app-tooltip={t("collaboration.privateChat.dismiss")} disabled={step.phase === "running"} onclick={() => void run(discardTarget)}><X size={14} /></button>
                {:else}
                  <button type="button" class="explorer-icon" aria-label={`${t("collaboration.privateChat.discard")}: ${row.title}`} aria-busy={runningOn(discardTarget)} data-app-tooltip={t("collaboration.privateChat.discard")} disabled={step.phase === "running"} onclick={() => void run(discardTarget)}><Trash size={14} /></button>
                {/if}
              </span>
            </div>
            {#if row.start.failure !== null}
              <p class="private-detail" role="alert">{t(`collaboration.privateChat.startFailure.${row.start.failure}`)}</p>
            {/if}
            {#if stepFailure !== null}
              <Notice class="text-panel-detail" title={t("collaboration.privateChat.actionFailed")} message={errorText(stepFailure)} onRetry={retryStep} retryLabel={t("collaboration.privateChat.retry")} />
            {/if}
          </div>
        {/each}
      {/if}
    {/if}
  </section>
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

<style>
  .private-section { margin-top: 0.5rem; }
  .private-heading { display: flex; min-height: var(--explorer-row-height); align-items: center; gap: 0.2rem; padding-inline-start: 0.5rem; color: var(--muted-foreground); }
  .private-toggle { display: flex; min-width: 0; min-height: var(--explorer-action-size); flex: 1; align-items: center; gap: 0.2rem; margin-inline-start: -0.5rem; border-radius: 0.375rem; padding-inline: 0.5rem; }
  .private-toggle:is(:hover, :focus-visible) { background: var(--explorer-icon-hover, var(--accent)); color: var(--foreground); }
  .private-picker { display: grid; gap: 0.125rem; margin-block: 0.125rem 0.375rem; }
  .private-row-group { position: relative; display: flex; min-width: 0; align-items: center; }
  .private-row { display: flex; width: 100%; min-width: 0; min-height: var(--explorer-row-height); flex: 1; align-items: center; gap: 0.375rem; border-radius: 0.35rem; padding: var(--explorer-row-padding) 0.5rem; color: var(--foreground); text-align: left; }
  .private-muted { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); }
  .private-state { flex: 0 1 auto; min-width: 0; overflow: hidden; color: var(--muted-foreground); font-size: calc(0.68rem * var(--type-scale)); text-overflow: ellipsis; white-space: nowrap; }
  .private-actions { opacity: 1; }
  .blocked-mark { display: flex; flex: 0 0 auto; color: var(--muted-foreground); }
  .unread-count { flex: 0 0 auto; color: var(--muted-foreground); font-size: calc(0.68rem * var(--type-scale)); font-variant-numeric: tabular-nums; }
  .private-detail { overflow-wrap: anywhere; padding-inline: 2rem 0.5rem; color: var(--muted-foreground); font-size: calc(0.68rem * var(--type-scale)); line-height: 1.4; }
  @media (pointer: coarse) { .private-heading > button, .private-actions > button { min-width: var(--touch-target-min); min-height: var(--touch-target-min); } }
</style>
