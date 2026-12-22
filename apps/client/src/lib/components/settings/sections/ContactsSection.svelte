<script lang="ts">
  import { onMount, tick } from "svelte";
  import { isRetryableCollaborationError } from "$lib/api/collaboration";
  import type { Contact } from "$lib/api/contacts";
  import AddContactDialog from "$lib/components/contacts/AddContactDialog.svelte";
  import ContactTrustDialog from "$lib/components/contacts/ContactTrustDialog.svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import ContactsBlocked from "$lib/components/settings/contacts/ContactsBlocked.svelte";
  import ContactsPeople from "$lib/components/settings/contacts/ContactsPeople.svelte";
  import ContactsShared from "$lib/components/settings/contacts/ContactsShared.svelte";
  import ContactsWaiting from "$lib/components/settings/contacts/ContactsWaiting.svelte";
  import InvitationServerRow from "$lib/components/settings/contacts/InvitationServerRow.svelte";
  import { rowRevision, runContactChange } from "$lib/components/settings/contacts/contact-actions";
  import { contactsPageRows } from "$lib/components/settings/contacts/contacts-page";
  import { prepareContacts } from "$lib/components/settings/contacts/prepare-contacts";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { contactsMutationErrorKey } from "$lib/contacts/presentation";
  import { isolateText } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
  import { getInvitations } from "$lib/stores/invitations.svelte";

  /**
   * Settings > Contacts, on one page: what waits for an answer, the person's contacts, what others share with them,
   * blocked people, and the server invitations travel through. A part with nothing to show is absent, and the page
   * shows once everything it lists was read, so nothing appears late.
   */

  /** How long the page may wait for what it lists before it shows with a loader. */
  const PREPARE_LIMIT_MS = 500;
  /** How long a row a notification opened stays marked. */
  const HIGHLIGHT_MS = 4000;
  /** Accepting, leaving, codes, and the invitation server need a computer; a phone lists and declines. */
  const desktopActions = __GANBARU_BUILD_PLATFORM__ !== "android";
  /** The phone shell already names the page in its header. */
  const headed = BUILD_PLATFORM_PROFILE.shell !== "mobile";
  const { t } = getLocalization();
  const contacts = getContacts();
  const invitations = getInvitations();
  const codes = getInvitationCodes();

  let page = $state<HTMLElement | null>(null);
  let preparation = $state<"reading" | "read" | "limitReached">("reading");
  let adding = $state(false);
  let trustTarget = $state<Contact | null>(null);
  let removeTarget = $state<Contact | null>(null);
  let blockTarget = $state<{ publicKey: string; displayName: string } | null>(null);

  const failure = $derived(invitations.failure);
  const rows = $derived(contactsPageRows(invitations.data, desktopActions ? codes.waiting : [], invitations.now));
  const listed = $derived((contacts.loaded || contacts.error !== null) && (invitations.data !== null || failure !== null));
  const ready = $derived(preparation === "limitReached" || (preparation === "read" && listed));
  /** Whether the page lists nobody and nothing, so it says what contacts are for. */
  const empty = $derived(
    contacts.loaded && invitations.data !== null
      && contacts.activeContacts.length + contacts.sentPending.length + contacts.receivedPending.length === 0
      && Object.values(rows).every((list) => list.length === 0),
  );

  onMount(() => {
    invitations.start();
    const limit = setTimeout(() => { preparation = "limitReached"; }, PREPARE_LIMIT_MS);
    void prepareContacts().then(() => {
      if (preparation === "reading") preparation = "read";
      return contacts.syncRequests();
    });
    invitations.setInboxVisible(true);
    return () => {
      clearTimeout(limit);
      invitations.setInboxVisible(false);
    };
  });

  const highlightListed = $derived.by(() => {
    const id = invitations.highlightedId;
    if (id === null || invitations.data === null || !ready) return null;
    return [...rows.invitations, ...rows.shared].some((row) => row.id === id);
  });

  /** Shows the invitation a notification opened: scrolled into view and marked for a moment. */
  $effect(() => {
    const id = invitations.highlightedId;
    const shown = highlightListed;
    if (id === null || shown === null) return;
    if (!shown) {
      invitations.clearHighlight(id);
      return;
    }
    void tick().then(() => page?.querySelector(`[data-row-anchor="${CSS.escape(id)}"]`)?.scrollIntoView({ block: "nearest" }));
    const timer = setTimeout(() => invitations.clearHighlight(id), HIGHLIGHT_MS);
    return () => clearTimeout(timer);
  });
</script>

{#if ready}
  <div class="contacts-page flex flex-col gap-6 pb-4" bind:this={page}>
    <div class="flex items-center justify-between gap-3 px-1">
      {#if empty}
        <p class="min-w-0 text-[0.866667rem] text-muted-foreground">{t("contacts.page.intro")}</p>
      {:else if headed}
        <h2 class="min-w-0 truncate text-base font-semibold text-foreground">{t("contacts.list.heading")}</h2>
      {/if}
      <button type="button" class={[SETTINGS_PRIMARY_BUTTON_CLASS, "ms-auto"]} aria-haspopup="dialog" onclick={() => { adding = true; }}>{t("contacts.list.add")}</button>
    </div>

    {#if contacts.error}
      <Notice
        message={t(`contacts.list.error.${contactsMutationErrorKey(contacts.error.code)}`)}
        onRetry={contacts.loaded ? undefined : () => contacts.refresh()}
        onDismiss={contacts.loaded ? () => contacts.clearError() : undefined}
      />
    {/if}
    {#if failure !== null && failure.action === null}
      <Notice
        message={t(`collaboration.share.error.${failure.error.code}`)}
        onRetry={isRetryableCollaborationError(failure.error.code) ? () => invitations.retry() : undefined}
        retryLabel={t("collaboration.inbox.retry")}
        onDismiss={invitations.data === null ? undefined : () => invitations.dismissError()}
        copy={false}
      />
    {/if}
    {#if !listed}<Loading label={t("contacts.page.loading")} layout="rows" />{/if}

    <ContactsWaiting {rows} {desktopActions} onBlock={(person) => { blockTarget = person; }} />
    <ContactsPeople
      onEditTrust={(contact) => { trustTarget = contact; }}
      onRemove={(contact) => { removeTarget = contact; }}
      onBlock={(contact) => { blockTarget = contact; }}
    />
    <ContactsShared {rows} {desktopActions} />
    {#if contacts.blocked.length > 0 || desktopActions}
      <div class="flex flex-col gap-2">
        <ContactsBlocked />
        {#if desktopActions}<InvitationServerRow />{/if}
      </div>
    {/if}
  </div>
{/if}

{#if adding}<AddContactDialog onClose={() => { adding = false; }} />{/if}
{#if trustTarget}<ContactTrustDialog contact={trustTarget} onClose={() => { trustTarget = null; }} />{/if}

{#if removeTarget}
  {@const target = removeTarget}
  <ConfirmDialog
    title={t("contacts.list.removeTitle")}
    message={t("contacts.list.removeMessage", isolateText(target.displayName))}
    confirmLabel={t("contacts.list.remove")}
    cancelLabel={t("contacts.invite.cancel")}
    onConfirm={() => { removeTarget = null; void runContactChange(() => contacts.remove(rowRevision(target))); }}
    onCancel={() => { removeTarget = null; }}
  />
{/if}

{#if blockTarget}
  {@const target = blockTarget}
  <ConfirmDialog
    title={t("contacts.list.blockTitle")}
    message={t("contacts.list.blockMessage", isolateText(target.displayName))}
    confirmLabel={t("contacts.list.block")}
    cancelLabel={t("contacts.invite.cancel")}
    onConfirm={() => { blockTarget = null; void runContactChange(() => contacts.block(target.publicKey)); }}
    onCancel={() => { blockTarget = null; }}
  />
{/if}

<style>
  .contacts-page { container-type: inline-size; }
  .contacts-page :global(.member-trailing) { gap: 0.375rem; }
  .contacts-page :global(.inbox-unread) { width: 0.5rem; height: 0.5rem; flex: 0 0 auto; margin-inline-end: 0.25rem; border-radius: 9999px; background: var(--primary); }
  .contacts-page :global(.inbox-row-below) { display: flex; flex-direction: column; gap: 0.25rem; padding-block-end: 0.375rem; padding-inline: calc(0.375rem + 28px + 0.6rem) 0.375rem; }
  /* A narrow page moves a row's answers under its text, so the sentence keeps its width. */
  @container (max-width: 30rem) {
    .contacts-page :global(.member-row:has([data-row-answer] + [data-row-answer])) { flex-wrap: wrap; }
    .contacts-page :global(.member-row:has([data-row-answer] + [data-row-answer]) .member-trailing) { width: 100%; justify-content: flex-end; }
    .contacts-page :global(.inbox-row-below) { padding-inline: 0.375rem; }
  }
</style>
