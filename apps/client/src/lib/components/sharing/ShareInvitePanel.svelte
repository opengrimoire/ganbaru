<script lang="ts">
  import { onMount, tick } from "svelte";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import X from "@lucide/svelte/icons/x";
  import type { Contact } from "$lib/api/contacts";
  import { readGrantableLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";

  /**
   * The "Add people" field at the top of the Share dialog, modelled on the Google Docs and Notion invite fields: type to
   * find a contact, pick one, choose the level beside it, and invite. Contacts who already hold a row are not offered.
   * On desktop the dialog's keyboard layer forwards arrow keys through `handleKeydown`; on mobile the field's own
   * handler gets them.
   */
  let {
    listedKeys,
    level,
    grantableLevels,
    disabled,
    pending,
    onLevelChange,
    onInvite,
    onOpenContacts,
  }: {
    /** Person keys that already appear in the access list. */
    listedKeys: ReadonlySet<string>;
    /** The level the next invite or invite code grants; the dialog owns it so the code uses the same choice. */
    level: GrantableAccessLevel;
    /** Levels the viewer may grant. */
    grantableLevels: readonly GrantableAccessLevel[];
    /** Another change is running. */
    disabled: boolean;
    /** This panel's invite is the change running. */
    pending: boolean;
    onLevelChange: (level: GrantableAccessLevel) => void;
    /** Sends the invitation; resolves true when it went through, so the field clears. */
    onInvite: (personKey: string) => Promise<boolean>;
    /** Opens Contacts to add someone, closing the dialog first. */
    onOpenContacts: () => void;
  } = $props();

  const AVATAR_SIZE = 22;
  const { t } = getLocalization();
  const contacts = getContacts();

  let query = $state("");
  let chosen = $state<Contact | null>(null);
  let searchFocused = $state(false);
  let activeIndex = $state(0);
  let section = $state<HTMLElement | null>(null);
  let inviteButton = $state<HTMLButtonElement | null>(null);

  const available = $derived(contacts.activeContacts.filter((contact) => !listedKeys.has(contact.publicKey)));
  const candidates = $derived(contacts.filter(query).filter((contact) => !listedKeys.has(contact.publicKey)));
  const listOpen = $derived(chosen === null && (searchFocused || query.trim() !== ""));
  const contactsLoading = $derived(!contacts.loaded && (contacts.loading || contacts.error === null));
  const levelOptions = $derived(grantableLevels.map((entry) => ({
    value: entry,
    label: t(`collaboration.share.level.${entry}`),
    summary: t(`collaboration.share.level.summary.${entry}`),
  })));

  onMount(() => { void contacts.ensureLoaded(); });

  $effect(() => {
    if (activeIndex >= candidates.length) activeIndex = Math.max(0, candidates.length - 1);
  });

  function searchInput(): HTMLInputElement | null {
    return section?.querySelector<HTMLInputElement>("input[type='search']") ?? null;
  }

  async function choose(contact: Contact): Promise<void> {
    chosen = contact;
    query = "";
    activeIndex = 0;
    await tick();
    inviteButton?.focus();
  }

  async function clearChosen(): Promise<void> {
    chosen = null;
    await tick();
    searchInput()?.focus();
  }

  async function invite(): Promise<void> {
    if (chosen === null || disabled) return;
    const succeeded = await onInvite(chosen.publicKey);
    if (!succeeded) return;
    chosen = null;
    await tick();
    searchInput()?.focus();
  }

  /** Moves through the candidate list with the arrow keys and picks the highlighted one with Enter. */
  export function handleKeydown(event: KeyboardEvent): void {
    if (!listOpen || candidates.length === 0) return;
    if (!(event.target instanceof HTMLInputElement) || event.target.type !== "search") return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      activeIndex = (activeIndex + 1) % candidates.length;
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      activeIndex = (activeIndex - 1 + candidates.length) % candidates.length;
    } else if (event.key === "Enter") {
      event.preventDefault();
      const contact = candidates[activeIndex];
      if (contact) void choose(contact);
    }
  }

  function handleFocusOut(event: FocusEvent): void {
    const next = event.relatedTarget;
    if (next instanceof Node && section?.contains(next)) return;
    searchFocused = false;
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  bind:this={section}
  class="invite-panel flex flex-col gap-1.5"
  aria-label={t("collaboration.share.invite.label")}
  onkeydown={handleKeydown}
  onfocusout={handleFocusOut}
>
  {#if contactsLoading}
    <Loading layout="inline" label={t("collaboration.share.invite.loadingContacts")} showLabel />
  {:else if contacts.error !== null && !contacts.loaded}
    <Notice message={t("collaboration.share.invite.contactsFailed")} onRetry={() => void contacts.refresh()} retryLabel={t("collaboration.share.retry")} copy={false} />
  {:else if contacts.activeContacts.length === 0}
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.invite.noContacts")}</p>
      <button type="button" class="menu-item w-auto" onclick={onOpenContacts}><UserRoundPlus size={14} /><span>{t("collaboration.share.invite.addContact")}</span></button>
    </div>
  {:else}
    <div class="invite-row">
      {#if chosen}
        <span class="field invite-chosen py-0">
          <PersonAvatar displayName={chosen.displayName} color={chosen.color} size={AVATAR_SIZE} />
          <span class="min-w-0 flex-1 truncate" dir="auto">{chosen.displayName}</span>
          <button type="button" class="grid shrink-0 place-items-center text-muted-foreground" aria-label={t("collaboration.share.invite.removePerson", chosen.displayName)} disabled={pending} onclick={() => void clearChosen()}><X size={14} /></button>
        </span>
      {:else}
        <div class="invite-search" onfocusin={() => { searchFocused = true; }}>
          <SearchField bind:value={query} label={t("collaboration.share.invite.label")} placeholder={t("collaboration.share.invite.searchPlaceholder")} clearLabel={t("collaboration.share.invite.clearSearch")} inline focusOnMount={false} />
        </div>
      {/if}
      <div class="invite-controls">
        <Select class="w-auto" value={level} options={levelOptions} ariaLabel={t("collaboration.share.invite.levelLabel")} inline appearance="quiet" contentAlign="end" disabled={disabled} onChange={(value) => { const next = readGrantableLevel(value); if (next !== null) onLevelChange(next); }} />
        <button bind:this={inviteButton} type="button" class="invite-action" disabled={chosen === null || disabled} aria-busy={pending} onclick={() => void invite()}>
          {#if pending}<Loading layout="inline" delay={0} />{/if}
          <span>{t("collaboration.share.invite.action")}</span>
        </button>
      </div>
    </div>
    {#if listOpen}
      {#if available.length === 0}
        <p class="px-1.5 text-panel-detail text-muted-foreground">{t("collaboration.share.invite.everyoneAdded")}</p>
      {:else if candidates.length === 0}
        <div class="flex flex-wrap items-center justify-between gap-1 px-1.5">
          <p class="text-panel-detail text-muted-foreground">{t("collaboration.share.invite.noMatches")}</p>
          <button type="button" class="menu-item w-auto" onclick={onOpenContacts}><UserRoundPlus size={14} /><span>{t("collaboration.share.invite.addContact")}</span></button>
        </div>
      {:else}
        <ul class="invite-candidates -mx-2 grid max-h-40 overflow-y-auto" role="listbox" aria-label={t("collaboration.share.invite.label")}>
          {#each candidates as contact, index (contact.id)}
            <li role="option" aria-selected={index === activeIndex}>
              <button type="button" class="menu-item" data-highlighted={index === activeIndex ? "" : undefined} tabindex="-1" disabled={disabled} onpointerenter={() => { activeIndex = index; }} onclick={() => void choose(contact)}>
                <PersonAvatar displayName={contact.displayName} color={contact.color} size={AVATAR_SIZE} />
                <span class="min-w-0 flex-1 truncate text-start" dir="auto">{contact.displayName}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  {/if}
</section>

<style>
  .invite-panel { container-type: inline-size; }
  .invite-row { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
  .invite-search, .invite-chosen { display: flex; min-width: 10rem; flex: 1 1 12rem; align-items: center; gap: 0.5rem; }
  .invite-controls { display: flex; flex: 0 0 auto; align-items: center; gap: 0.25rem; margin-inline-start: auto; }
  .invite-action {
    display: inline-flex; height: var(--control-height); flex-shrink: 0; align-items: center; gap: 0.375rem;
    border-radius: var(--radius-floating-item); background: var(--primary); padding-inline: 0.75rem;
    color: var(--primary-foreground); font-size: var(--panel-detail-font-size); font-weight: 500;
  }
  .invite-action:disabled { opacity: 0.4; }
  @container (max-width: 18rem) {
    .invite-controls { width: 100%; justify-content: flex-end; }
  }
</style>
