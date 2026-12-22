<script lang="ts">
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import RowButton from "$lib/components/invitations/RowButton.svelte";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import { personSecondaryName } from "$lib/contacts/names";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { rowRevision, runContactChange } from "./contact-actions";

  /** People this person blocked, and the way to unblock them. Shown only while someone is blocked. */
  const { t } = getLocalization();
  const contacts = getContacts();
</script>

{#if contacts.blocked.length > 0}
  <div class="flex min-w-0 flex-col gap-2">
    <SettingsActionRow label={t("contacts.page.blocked")} description={t("contacts.page.blockedDescription")} />
    <ul class="grid">
      {#each contacts.blocked as contact (contact.id)}
        <MemberRow name={contact.displayName} subtitle={personSecondaryName(contact)}>
          {#snippet avatar()}<PersonAvatar displayName={contact.displayName} color={contact.color} size={SETTINGS_ROW_AVATAR_SIZE} />{/snippet}
          {#snippet trailing()}<RowButton label={t("contacts.blocked.unblock")} onclick={() => void runContactChange(() => contacts.unblock(rowRevision(contact)))} />{/snippet}
        </MemberRow>
      {/each}
    </ul>
  </div>
{/if}
