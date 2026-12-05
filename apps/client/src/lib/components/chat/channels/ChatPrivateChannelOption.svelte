<script lang="ts">
  import type { CollaborationErrorCode, ShareBlock } from "$lib/api/collaboration";
  import { startsOnEnrolledDesktop } from "$lib/chat/private-conversations";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPrivateConversations, privateConversationsView } from "$lib/stores/private-conversations.svelte";

  /**
   * The private choice of a new channel, turned off with the reason when the project is not shared or this device may
   * not start a private channel in it. The channel dialog's People section picks who the channel admits. It reads the
   * project's private conversations from the store the Chat sidebar already fills, so the row shows with the rest of
   * the dialog; before a first answer the switch stays off.
   */
  let {
    projectId,
    enabled = $bindable(false),
    viaEnrolledDesktop = $bindable(false),
    disabled = false,
  }: {
    projectId: string;
    enabled?: boolean;
    /** Whether one of the person's enrolled computers creates the channel because this device cannot found it. */
    viaEnrolledDesktop?: boolean;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  const privateConversations = getPrivateConversations();

  /** Whether this device may start a private channel in the project, and why not when it may not. */
  type Availability =
    | { phase: "pending" }
    | { phase: "open" }
    | { phase: "unavailable"; reason: { kind: "not_shared" } | { kind: "blocked"; block: ShareBlock } }
    | { phase: "failed"; code: CollaborationErrorCode };

  const read = $derived(privateConversations.read(projectId));
  const view = $derived(privateConversationsView(read));
  const availability = $derived.by((): Availability => {
    if (view) {
      if (!view.projectShared) return { phase: "unavailable", reason: { kind: "not_shared" } };
      if (view.block !== null) return { phase: "unavailable", reason: { kind: "blocked", block: view.block } };
      return { phase: "open" };
    }
    if (read.phase !== "failed") return { phase: "pending" };
    return read.code === "desktop_only"
      ? { phase: "unavailable", reason: { kind: "blocked", block: "desktop_only" } }
      : { phase: "failed", code: read.code };
  });

  $effect(() => {
    privateConversations.ensure(projectId);
  });

  $effect(() => {
    viaEnrolledDesktop = view !== null && startsOnEnrolledDesktop(view);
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
</script>

{#if availability.phase === "failed"}
  <Notice class="text-panel-detail" title={t("collaboration.privateChat.privateOption")} message={t(`collaboration.share.error.${availability.code}`)} onRetry={() => privateConversations.reload(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
{:else}
  <div class="private-option">
    <span class="grid min-w-0 gap-0.5">
      <span class="text-sm">{t("collaboration.privateChat.privateOption")}</span>
      {#if hint}<span class="private-hint">{hint}</span>{/if}
    </span>
    <Switch checked={enabled} ariaLabel={t("collaboration.privateChat.privateOption")} disabled={disabled || availability.phase !== "open"} onChange={(next) => { enabled = next; }} />
  </div>
{/if}

<style>
  .private-option { display: flex; min-width: 0; align-items: center; justify-content: space-between; gap: 0.75rem; }
  .private-hint { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); line-height: 1.4; }
</style>
