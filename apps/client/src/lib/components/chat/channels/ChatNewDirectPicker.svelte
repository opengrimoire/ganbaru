<script lang="ts">
  import { untrack } from "svelte";
  import { normalizeCollaborationError, openDirectConversation, startDirectConversation } from "$lib/api/collaboration";
  import {
    directConversationStanding,
    privateCandidates,
    privateConversationRows,
    startsOnEnrolledDesktop,
    type PrivateSetupReport,
  } from "$lib/chat/private-conversations";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import type { PersonPickState, PickablePeopleRead, PickablePerson } from "$lib/components/contacts/model";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ChatDirectConversationTarget } from "$lib/stores/chat.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";

  /**
   * The people picker that starts a direct message: choosing a person opens the conversation with them, or asks a
   * enrolled computer to start it where this device cannot, with the start's progress and failure on the person's row.
   */
  let {
    projectId,
    anchor,
    horizontalAlign = "start",
    onOpened,
    onClose,
  }: {
    projectId: string;
    /** Trigger the desktop panel anchors to; the mobile sheet ignores it. */
    anchor: HTMLElement | null;
    horizontalAlign?: "start" | "end";
    /**
     * Opens the direct conversation a pick reached, with who its setup left out when this device set it up, so the
     * conversation's row can name them.
     */
    onOpened: (target: ChatDirectConversationTarget, report: PrivateSetupReport | null) => void;
    /** Closes the picker, also after a pick that an enrolled computer starts. */
    onClose: () => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const contacts = getContacts();
  const projectPeople = getProjectPeople();
  const privateConversations = getPrivateConversations();

  const blockedKeys = $derived(new Set(contacts.blocked.map((contact) => contact.publicKey)));
  const read = $derived(privateConversations.read(projectId));
  const view = $derived(privateConversationsView(read));
  const peopleRead = $derived(projectPeople.read(projectId));
  /** The people a direct message may start with: everyone active in the project but the reader and whom they blocked. */
  const people = $derived.by((): PickablePeopleRead => {
    if (read.phase === "failed") return { phase: "failed", retry: () => privateConversations.reload(projectId) };
    if (peopleRead.phase === "failed") return { phase: "failed", retry: () => void projectPeople.reload(projectId) };
    if (view === null || peopleRead.phase !== "loaded") return { phase: "loading" };
    const unknownName = t("collaboration.privateChat.unknownPerson");
    return { phase: "loaded", people: privateCandidates(peopleRead.access.members, unknownName, localization.locale, blockedKeys) };
  });

  /** The pick and the project it was made in, so a late answer never lands on another project's picker. */
  let pick = $state.raw<{ projectId: string; state: PersonPickState }>({ projectId: untrack(() => projectId), state: { phase: "idle" } });
  const pickState = $derived(pick.projectId === projectId ? pick.state : { phase: "idle" as const });

  $effect(() => {
    privateConversations.ensure(projectId);
    projectPeople.ensure(projectId);
  });

  $effect(() => {
    void contacts.ensureLoaded().catch(() => undefined);
  });

  /** Whether the pick of `person` in `owner` is still the one running, so its answer may land. */
  function stillRunning(owner: string, person: PickablePerson): boolean {
    return pick.projectId === owner && pick.state.phase === "running" && pick.state.personKey === person.personKey;
  }

  /** Starts the direct conversation with `person` unless another pick is running. */
  async function choose(person: PickablePerson): Promise<void> {
    if (pickState.phase === "running") return;
    const owner = projectId;
    const current = view;
    pick = { projectId: owner, state: { phase: "running", personKey: person.personKey } };
    try {
      if (current !== null && startsOnEnrolledDesktop(current)) {
        const answer = await startDirectConversation(owner, person.personKey);
        if (!stillRunning(owner, person)) return;
        pick = { projectId: owner, state: { phase: "idle" } };
        if (answer.kind !== "opened") {
          onClose();
          return;
        }
        const row = privateConversationRows(current, t("collaboration.privateChat.unknownPerson"), localization.locale)
          .find((entry) => entry.conversation.conversationId === answer.conversationId);
        onOpened({
          conversationId: answer.conversationId,
          projectId: owner,
          title: row?.title ?? person.name,
          standing: row
            ? directConversationStanding(row)
            : { state: "active", partnerAdmitted: true, canFinish: false, partnerLeft: false, partnerKey: person.personKey },
        }, null);
        return;
      }
      const settled = await openDirectConversation(owner, person.personKey);
      if (!stillRunning(owner, person)) return;
      pick = { projectId: owner, state: { phase: "idle" } };
      onOpened({
        conversationId: settled.conversationId,
        projectId: owner,
        title: person.name,
        standing: { state: settled.state, partnerAdmitted: settled.notAdded.length === 0, canFinish: false, partnerLeft: false, partnerKey: person.personKey },
      }, settled);
    } catch (error: unknown) {
      if (!stillRunning(owner, person)) return;
      const message = t(`collaboration.share.error.${normalizeCollaborationError(error).code}`);
      pick = { projectId: owner, state: { phase: "failed", person, message } };
    }
  }
</script>

<ParticipantPicker
  {anchor}
  title={t("collaboration.privateChat.openDirect")}
  includeContacts={false}
  {people}
  mode="single"
  pick={pickState}
  {horizontalAlign}
  footerAction={{ label: t("collaboration.privateChat.newMember"), run: () => undefined }}
  onPick={(person) => void choose(person)}
  {onClose}
/>
