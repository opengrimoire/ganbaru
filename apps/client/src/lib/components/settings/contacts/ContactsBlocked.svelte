<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import RowButton from "$lib/components/invitations/RowButton.svelte";
  import { personSecondaryName } from "$lib/contacts/names";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { rowRevision, runContactChange } from "./contact-actions";

  /** People this person blocked, folded into one row until it is opened. */
  const AVATAR_SIZE = 28;
  const { t } = getLocalization();
  const contacts = getContacts();
  const listId = $props.id();
  let expanded = $state(false);
</script>

{#if contacts.blocked.length > 0}
  <section class="flex flex-col gap-1">
    <button type="button" class="menu-item justify-between px-1" aria-expanded={expanded} aria-controls={listId} onclick={() => { expanded = !expanded; }}>
      <span class="text-[0.866667rem]">{t("contacts.page.blocked", contacts.blocked.length)}</span>
      <ChevronRight size={16} class={["shrink-0 text-muted-foreground transition-transform motion-reduce:transition-none", expanded && "rotate-90"]} aria-hidden="true" />
    </button>
    <ul id={listId} class="grid" hidden={!expanded}>
      {#if expanded}
        {#each contacts.blocked as contact (contact.id)}
          <MemberRow name={contact.displayName} subtitle={personSecondaryName(contact)}>
            {#snippet avatar()}<PersonAvatar displayName={contact.displayName} color={contact.color} size={AVATAR_SIZE} />{/snippet}
            {#snippet trailing()}<RowButton label={t("contacts.blocked.unblock")} onclick={() => void runContactChange(() => contacts.unblock(rowRevision(contact)))} />{/snippet}
          </MemberRow>
        {/each}
      {/if}
    </ul>
  </section>
{/if}
