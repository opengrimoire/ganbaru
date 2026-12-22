<script lang="ts">
  import type { Contact } from "$lib/api/contacts";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import RowButton from "$lib/components/invitations/RowButton.svelte";
  import RowMenu from "$lib/components/invitations/RowMenu.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { personSecondaryName } from "$lib/contacts/names";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { rowRevision, runContactChange } from "./contact-actions";

  /** The person's contacts, and the people they asked who have not answered. */
  let { onEditTrust, onRemove, onBlock }: {
    onEditTrust: (contact: Contact) => void;
    onRemove: (contact: Contact) => void;
    onBlock: (contact: Contact) => void;
  } = $props();

  const AVATAR_SIZE = 28;
  /** The list searches once it no longer reads at a glance. */
  const SEARCH_FROM = 9;
  const { t } = getLocalization();
  const contacts = getContacts();
  let query = $state("");
  const searchable = $derived(contacts.activeContacts.length >= SEARCH_FROM);
  const people = $derived(searchable ? contacts.filter(query) : contacts.activeContacts);
  const asked = $derived(searchable && query.trim() !== "" ? [] : contacts.sentPending);
</script>

{#if contacts.activeContacts.length + contacts.sentPending.length > 0}
  <section class="flex flex-col gap-1">
    <h3 class="px-1 panel-heading">{t("contacts.page.people")}</h3>
    {#if searchable}
      <div class="flex px-1 py-1">
        <SearchField inline focusOnMount={false} bind:value={query} label={t("contacts.list.search")} clearLabel={t("contacts.list.clearSearch")} />
      </div>
    {/if}
    <ul class="grid">
      {#each people as contact (contact.id)}
        <MemberRow name={contact.displayName} subtitle={personSecondaryName(contact)}>
          {#snippet avatar()}<PersonAvatar displayName={contact.displayName} color={contact.color} size={AVATAR_SIZE} />{/snippet}
          {#snippet trailing()}
            <RowMenu
              name={contact.displayName}
              items={[
                { label: t("contacts.list.editTrust"), onSelect: () => onEditTrust(contact) },
                { label: t("contacts.list.remove"), onSelect: () => onRemove(contact) },
                { label: t("contacts.list.block"), destructive: true, onSelect: () => onBlock(contact) },
              ]}
            />
          {/snippet}
        </MemberRow>
      {/each}
      {#each asked as request (request.id)}
        <MemberRow name={request.displayName} detail={request.lastErrorCode ? t("contacts.list.deliveryRetrying") : t("contacts.list.requestSent")} stacked>
          {#snippet avatar()}<PersonAvatar displayName={request.displayName} color={request.color} size={AVATAR_SIZE} />{/snippet}
          {#snippet trailing()}<RowButton label={t("contacts.list.cancel")} onclick={() => void runContactChange(() => contacts.cancel(rowRevision(request)))} />{/snippet}
        </MemberRow>
      {/each}
    </ul>
    {#if people.length + asked.length === 0}<p class="px-2 text-panel-detail text-muted-foreground">{t("contacts.list.noMatches")}</p>{/if}
  </section>
{/if}
