<script lang="ts">
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import { peopleInTierOrder, type TieredPerson } from "$lib/chat/channel-people";
  import { privateCandidates } from "$lib/chat/private-conversations";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import type { ParticipantSelection, PickablePeopleRead, PickablePerson } from "$lib/components/contacts/model";
  import ParticipantPicker from "$lib/components/contacts/ParticipantPicker.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { ownRowName } from "$lib/contacts/names";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import ChatMemberSection from "./ChatMemberSection.svelte";

  /** Who a private channel admits besides the reader, picked among the project's active members. */
  let {
    projectId,
    people = $bindable([]),
    disabled = false,
    maxPeople = null,
  }: {
    projectId: string;
    people?: readonly PickablePerson[];
    disabled?: boolean;
    /** The most people the channel may start with, or null for any number. */
    maxPeople?: number | null;
  } = $props();

  const AVATAR_SIZE = 26;
  const contacts = getContacts();
  const preferences = getPreferences();
  const projectPeople = getProjectPeople();
  const localization = getLocalization();
  const { t } = localization;

  let addButton = $state<HTMLButtonElement | null>(null);
  let picking = $state(false);

  type Row = TieredPerson & { person: PickablePerson | null };

  const compareNames = $derived(new Intl.Collator(localization.locale, { sensitivity: "base" }).compare);
  const pickedKeys = $derived(new Set(people.map((person) => person.personKey)));
  const rows = $derived(peopleInTierOrder<Row>([
    {
      person: null,
      tier: "administrator",
      isSelf: true,
      personKey: contacts.identity?.publicKey ?? "",
      name: ownRowName(preferences.profileDisplayName, { suffix: t("chat.organization.youSuffix"), alone: t("contacts.you") }),
    },
    ...people.map((person): Row => ({ person, tier: "member", isSelf: false, personKey: person.personKey, name: person.name })),
  ], compareNames));

  $effect(() => projectPeople.ensure(projectId));

  /** Who the picker offers. */
  const pickable = $derived.by((): PickablePeopleRead => {
    const read = projectPeople.read(projectId);
    if (read.phase === "failed") return { phase: "failed", retry: () => void projectPeople.reload(projectId) };
    const access = read.phase === "loaded" ? read.access : read.phase === "loading" && read.previous?.kind === "access" ? read.previous.access : null;
    if (access === null) return { phase: "loading" };
    const blocked = new Set(contacts.blocked.map((contact) => contact.publicKey));
    return { phase: "loaded", people: privateCandidates(access.members, t("chat.organization.unknownPerson"), localization.locale, blocked) };
  });

  function add({ people: picked }: ParticipantSelection): void {
    people = [...people, ...picked.filter((person) => !pickedKeys.has(person.personKey))];
    picking = false;
  }

  function drop(personKey: string): void {
    people = people.filter((person) => person.personKey !== personKey);
  }
</script>

<ChatMemberSection
  heading={t("chat.organization.people")}
  {rows}
  key={(row) => row.personKey}
  rowName={(row) => row.name}
  others={(count) => t("chat.organization.otherMembers", count)}
  avatarSize={AVATAR_SIZE}
>
  {#snippet action()}
    <button bind:this={addButton} type="button" class="row-text-action" aria-haspopup="dialog" aria-expanded={picking} {disabled} data-add-people onclick={() => { picking = true; }}><UserRoundPlus size={13} />{t("chat.organization.addPeople")}</button>
  {/snippet}
  {#snippet row(entry)}
    {@const picked = entry.person}
    <MemberRow name={entry.name}>
      {#snippet avatar()}
        {#if picked}<SharePersonAvatar personKey={picked.personKey} name={picked.name} hue={picked.hue} size={AVATAR_SIZE} />{:else}<LocalPersonAvatar size={AVATAR_SIZE} />{/if}
      {/snippet}
      {#snippet trailing()}
        {#if picked}
          <button type="button" class="dialog-icon-button" aria-label={t("chat.organization.removePerson", picked.name)} {disabled} onclick={() => drop(picked.personKey)}><X size={14} /></button>
        {:else}
          <MemberRoleChip label={t("contacts.role.administrator")} />
        {/if}
      {/snippet}
    </MemberRow>
  {/snippet}
</ChatMemberSection>

{#if picking}
  <ParticipantPicker
    anchor={addButton}
    title={t("chat.organization.addPeople")}
    people={pickable}
    memberPersonKeys={pickedKeys}
    includeContacts={false}
    maxSelected={maxPeople === null ? null : Math.max(0, maxPeople - people.length)}
    onConfirm={add}
    onClose={() => { picking = false; }}
  />
{/if}

<style>
  .dialog-icon-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .dialog-icon-button:hover:not(:disabled) { background: var(--accent); color: var(--foreground); }
  .dialog-icon-button:disabled { opacity: 0.45; }
  @media (pointer: coarse) { .dialog-icon-button { width: 2.5rem; height: 2.5rem; } }
</style>
