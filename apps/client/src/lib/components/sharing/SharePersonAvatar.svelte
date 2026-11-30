<script lang="ts">
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { personColor } from "./person-color";

  /**
   * The one avatar the Share dialog draws a person with: the viewer's own picture for their row, a contact's card color
   * for a contact, and the theme palette slot of the person's hue for anyone else.
   */
  let {
    personKey,
    name,
    hue,
    isSelf = false,
    size = 26,
  }: {
    personKey: string;
    name: string;
    hue: number;
    isSelf?: boolean;
    size?: number;
  } = $props();

  const contacts = getContacts();
  const contactColor = $derived(contacts.activeContacts.find((contact) => contact.publicKey === personKey)?.color ?? null);
</script>

{#if isSelf}
  <LocalPersonAvatar {size} />
{:else}
  <PersonAvatar displayName={name} color={personColor(contactColor, hue)} {size} />
{/if}
