<script lang="ts">
  import { onMount } from "svelte";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import type { Contact } from "$lib/api/contacts";
  import { DEFAULT_INVITE_LEVEL, readGrantableLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import type { UtcTimestamp } from "$lib/chat/contracts";
  import { clampEndsAt } from "./access-list";
  import type { ShareRequest } from "./sharing-flow";

  /**
   * Picks one contact and an access level, then asks for an invitation. Contacts who already hold a row are not
   * offered, and no level above the viewer's own access is offered. Only the anchoring device sends invitations, so
   * elsewhere the panel says so and stays inactive.
   */
  let {
    listedKeys,
    busy,
    anchoredHere,
    grantableLevels,
    ownAccessEndsAt,
    onRequest,
  }: {
    /** Person keys that already appear in the access list. */
    listedKeys: ReadonlySet<string>;
    busy: boolean;
    /** Whether this device anchors the scope. */
    anchoredHere: boolean;
    /** Levels the viewer may grant. */
    grantableLevels: readonly GrantableAccessLevel[];
    /** When the viewer's own access ends; invitations end no later. */
    ownAccessEndsAt: UtcTimestamp | null;
    onRequest: (request: ShareRequest) => void;
  } = $props();

  const AVATAR_SIZE = 22;
  const { t } = getLocalization();
  const contacts = getContacts();

  let query = $state("");
  let chosen = $state<Contact | null>(null);
  let level = $state<GrantableAccessLevel>(DEFAULT_INVITE_LEVEL);

  const candidates = $derived(contacts.filter(query).filter((contact) => !listedKeys.has(contact.publicKey)));
  const hasAnyCandidate = $derived(contacts.activeContacts.some((contact) => !listedKeys.has(contact.publicKey)));
  const effectiveLevel = $derived(
    grantableLevels.includes(level) ? level : (grantableLevels.includes(DEFAULT_INVITE_LEVEL) ? DEFAULT_INVITE_LEVEL : (grantableLevels[0] ?? level)),
  );
  const levelOptions = $derived(grantableLevels.map((entry) => ({
    value: entry,
    label: t(`collaboration.share.level.${entry}`),
    summary: t(`collaboration.share.level.summary.${entry}`),
  })));

  onMount(() => { void contacts.ensureLoaded(); });

  function invite(): void {
    if (chosen === null || busy || !anchoredHere) return;
    onRequest({ kind: "invite", personKey: chosen.publicKey, level: effectiveLevel, accessEndsAt: clampEndsAt(null, ownAccessEndsAt) });
    chosen = null;
    query = "";
  }
</script>

<section class="flex flex-col gap-2" aria-label={t("collaboration.share.invite.heading")}>
  <div class="menu-label -mx-2">{t("collaboration.share.invite.heading")}</div>
  {#if !anchoredHere}<p class="text-panel-detail text-muted-foreground">{t("collaboration.share.invite.mailboxHint")}</p>{/if}
  {#if chosen}
    <div class="flex items-center gap-2">
      <span class="field flex min-w-0 flex-1 items-center gap-2 py-0">
        <PersonAvatar displayName={chosen.displayName} color={chosen.color} size={AVATAR_SIZE} />
        <span class="min-w-0 flex-1 truncate" dir="auto">{chosen.displayName}</span>
        <button type="button" class="grid shrink-0 place-items-center text-muted-foreground" aria-label={t("collaboration.share.invite.cancelPerson")} onclick={() => { chosen = null; }}><X size={14} /></button>
      </span>
      <Select value={effectiveLevel} options={levelOptions} ariaLabel={t("collaboration.share.invite.levelLabel")} inline appearance="quiet" contentAlign="end" disabled={busy} onChange={(value) => { level = readGrantableLevel(value) ?? effectiveLevel; }} />
      <button type="button" class="inline-flex h-(--control-height) shrink-0 items-center gap-1.5 rounded-floating-item bg-primary px-3 text-panel-detail font-medium text-primary-foreground disabled:opacity-40" disabled={busy || !anchoredHere} onclick={invite}>
        <UserRoundPlus size={14} /><span>{t("collaboration.share.invite.action")}</span>
      </button>
    </div>
  {:else if !hasAnyCandidate}
    <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.invite.noContacts")}</p>
  {:else}
    <SearchField bind:value={query} label={t("collaboration.share.invite.pickPerson")} placeholder={t("collaboration.share.invite.searchPlaceholder")} clearLabel={t("common.close")} inline focusOnMount={false} />
    {#if candidates.length === 0}
      <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.invite.noMatches")}</p>
    {:else}
      <ul class="invite-candidates -mx-2 grid max-h-40 overflow-y-auto">
        {#each candidates as contact (contact.id)}
          <li>
            <button type="button" class="menu-item" disabled={busy} onclick={() => { chosen = contact; }}>
              <PersonAvatar displayName={contact.displayName} color={contact.color} size={AVATAR_SIZE} />
              <span class="min-w-0 flex-1 truncate text-start" dir="auto">{contact.displayName}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

