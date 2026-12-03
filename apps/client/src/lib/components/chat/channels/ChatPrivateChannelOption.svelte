<script lang="ts">
  import {
    listPrivateConversations,
    normalizeCollaborationError,
    type CollaborationErrorCode,
    type ShareBlock,
  } from "$lib/api/collaboration";
  import { startsOnLinkedDesktop } from "$lib/chat/private-conversations";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * The private choice of a new channel, turned off with the reason when the project is not shared or this device may
   * not start a private channel in it. The channel dialog's People section picks who the channel admits.
   */
  let {
    projectId,
    enabled = $bindable(false),
    viaLinkedDesktop = $bindable(false),
    disabled = false,
  }: {
    projectId: string;
    enabled?: boolean;
    /** Whether one of the person's linked computers creates the channel because this device cannot found it. */
    viaLinkedDesktop?: boolean;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();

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
  <Notice class="text-panel-detail" title={t("collaboration.privateChat.privateOption")} message={t(`collaboration.share.error.${availability.code}`)} onRetry={() => check(projectId)} retryLabel={t("collaboration.privateChat.retry")} />
{:else if availability.phase !== "loading"}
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
