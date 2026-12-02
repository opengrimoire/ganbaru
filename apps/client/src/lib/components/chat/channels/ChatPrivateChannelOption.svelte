<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import {
    listPrivateConversations,
    MAX_PRIVATE_CHANNEL_MEMBERS,
    normalizeCollaborationError,
    type CollaborationErrorCode,
    type ShareBlock,
  } from "$lib/api/collaboration";
  import { privateCandidates, startsOnLinkedDesktop, togglePicked } from "$lib/chat/private-conversations";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";

  /**
   * The private choice of a new channel, with the project members the channel admits, or turned off with the reason
   * when the project is not shared or this device may not start a private channel in it.
   */
  let {
    projectId,
    enabled = $bindable(false),
    picked = $bindable<ReadonlySet<string>>(new Set()),
    viaLinkedDesktop = $bindable(false),
    disabled = false,
  }: {
    projectId: string;
    enabled?: boolean;
    picked?: ReadonlySet<string>;
    /** Whether one of the person's linked computers creates the channel because this device cannot found it. */
    viaLinkedDesktop?: boolean;
    disabled?: boolean;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const projectPeople = getProjectPeople();
  const contacts = getContacts();
  /** The people this person blocked, whom no private conversation lists. */
  const blockedKeys = $derived(new Set(contacts.blocked.map((contact) => contact.publicKey)));

  /**
   * Whether this device may start a private channel in the project, and why not when it may not, keyed by a token so a
   * late answer never lands on a newer read.
   */
  type Availability =
    | { phase: "loading"; token: number }
    | { phase: "open" }
    | { phase: "unavailable"; reason: { kind: "not_shared" } | { kind: "blocked"; block: ShareBlock } }
    | { phase: "failed"; code: CollaborationErrorCode };

  let availability = $state.raw<Availability>({ phase: "loading", token: 0 });
  let nextToken = 0;

  const peopleRead = $derived(projectPeople.read(projectId));
  const candidates = $derived(
    peopleRead.phase === "loaded"
      ? privateCandidates(peopleRead.access.members, t("collaboration.privateChat.unknownPerson"), localization.locale, blockedKeys)
      : [],
  );

  function check(target: string): Promise<boolean> {
    const token = ++nextToken;
    availability = { phase: "loading", token };
    return listPrivateConversations(target).then(
      (view) => {
        if (availability.phase === "loading" && availability.token === token) {
          availability = !view.projectShared
            ? { phase: "unavailable", reason: { kind: "not_shared" } }
            : view.block !== null
              ? { phase: "unavailable", reason: { kind: "blocked", block: view.block } }
              : { phase: "open" };
          viaLinkedDesktop = startsOnLinkedDesktop(view);
        }
        return true;
      },
      (error: unknown) => {
        const code = normalizeCollaborationError(error).code;
        if (availability.phase === "loading" && availability.token === token) {
          availability = code === "desktop_only"
            ? { phase: "unavailable", reason: { kind: "blocked", block: "desktop_only" } }
            : { phase: "failed", code };
        }
        return false;
      },
    );
  }

  $effect(() => {
    void check(projectId);
  });

  $effect(() => {
    if (!enabled) return;
    projectPeople.ensure(projectId);
    void contacts.ensureLoaded().catch(() => undefined);
  });

  $effect(() => {
    if (availability.phase !== "open" && enabled) enabled = false;
  });

  /** The hint under the private choice: what it does when open, or why this device cannot start one. */
  const hint = $derived.by((): string | null => {
    if (availability.phase === "open") return t("collaboration.privateChat.privateHint");
    if (availability.phase !== "unavailable") return null;
    return availability.reason.kind === "not_shared"
      ? t("collaboration.privateChat.notShared")
      : t(`collaboration.share.block.${availability.reason.block}`);
  });

  function toggle(personKey: string): void {
    picked = togglePicked(picked, personKey, MAX_PRIVATE_CHANNEL_MEMBERS);
  }
</script>

{#if availability.phase === "failed"}
  <Notice class="text-panel-detail" title={t("collaboration.privateChat.privateOption")} message={t(`collaboration.share.error.${availability.code}`)} onRetry={() => check(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
{:else if availability.phase !== "loading"}
  <div class="grid gap-1.5">
    <div class="private-option">
      <span class="grid min-w-0 gap-0.5">
        <span class="text-sm">{t("collaboration.privateChat.privateOption")}</span>
        {#if hint}<span class="private-hint">{hint}</span>{/if}
      </span>
      <Switch checked={enabled} ariaLabel={t("collaboration.privateChat.privateOption")} disabled={disabled || availability.phase !== "open"} onChange={(next) => { enabled = next; }} />
    </div>
    {#if enabled}
      <div class="grid gap-1" role="group" aria-label={t("collaboration.privateChat.members")}>
        <span class="private-hint">{t("collaboration.privateChat.membersHint", MAX_PRIVATE_CHANNEL_MEMBERS)}</span>
        {#if peopleRead.phase === "failed"}
          <Notice class="text-panel-detail" message={t("collaboration.privateChat.membersFailed")} onRetry={() => projectPeople.reload(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
        {:else if peopleRead.phase !== "loaded"}
          <span class="private-hint flex items-center gap-1.5" role="status"><LoaderCircle size={12} class="animate-spin" />{t("collaboration.privateChat.loadingMembers")}</span>
        {:else if candidates.length === 0}
          <span class="private-hint">{t("collaboration.privateChat.noCandidates")}</span>
        {:else}
          <ul class="private-members">
            {#each candidates as person (person.personKey)}
              <li>
                <label class="private-member">
                  <Checkbox checked={picked.has(person.personKey)} disabled={disabled || (!picked.has(person.personKey) && picked.size >= MAX_PRIVATE_CHANNEL_MEMBERS)} onChange={() => toggle(person.personKey)} />
                  <span class="min-w-0 truncate text-sm">{person.name}</span>
                </label>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .private-option { display: flex; min-width: 0; align-items: center; justify-content: space-between; gap: 0.75rem; }
  .private-hint { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; }
  .private-members { display: grid; max-height: 12rem; overflow-y: auto; }
  .private-member { display: flex; min-width: 0; min-height: 2rem; align-items: center; gap: 0.5rem; border-radius: 0.375rem; padding-inline: 0.375rem; }
  .private-member:hover { background: var(--accent); }
  @media (pointer: coarse) { .private-member { min-height: var(--touch-target-min); } }
</style>
