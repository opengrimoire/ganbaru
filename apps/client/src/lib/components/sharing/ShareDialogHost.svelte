<!--
  @component
  The Share dialog opened from a menu item rather than a Share button. It imports the dialog on its first open, and a
  failed import shows its notice with a retry beside the anchor.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ScopeRef } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { ENTRY_CLOSED, openShareDialog, settleShareDialog, showsDialogLoadFailure, type EntryOpen } from "./entry-open";
  import { loadShareDialog, readShareDialog, type ShareDialogComponent } from "./share-dialog-registry";

  let {
    scope,
    title,
    anchor,
    mobileLayout = false,
    onClose,
  }: {
    scope: ScopeRef;
    /** The name the invitee sees before joining. */
    title: string;
    /** The control the dialog and its failure notice sit beside. */
    anchor: HTMLElement | null;
    mobileLayout?: boolean;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  let open = $state.raw<EntryOpen<ShareDialogComponent>>(ENTRY_CLOSED);
  let failurePanel = $state<HTMLDivElement | null>(null);

  /** Opens the dialog for `target`; the wait keeps the scope and request id, so a late import lands only on its own open. */
  async function show(target: ScopeRef, retry: boolean): Promise<boolean> {
    const next = openShareDialog(open, target, retry ? null : readShareDialog());
    open = next;
    if (next.kind !== "dialog" || next.load.status !== "loading") return next.kind === "dialog";
    const requestId = next.load.requestId;
    try {
      const component = await loadShareDialog(retry);
      open = settleShareDialog(open, target, requestId, { ok: true, component });
      return open.kind === "dialog" && open.load.status === "ready";
    } catch (error: unknown) {
      console.error("Load the Share dialog failed", error);
      open = settleShareDialog(open, target, requestId, { ok: false, error });
      if (!retry) {
        await tick();
        failurePanel?.focus();
      }
      return false;
    }
  }

  $effect(() => {
    const target: ScopeRef = { kind: scope.kind, rootKey: scope.rootKey };
    untrack(() => void show(target, false));
  });
</script>

{#if open.kind === "dialog" && open.load.status === "ready"}
  {@const ShareDialog = open.load.component}
  <ShareDialog {anchor} target={{ scope, title, parent: null }} {mobileLayout} {onClose} />
{:else if showsDialogLoadFailure(open) && anchor !== null}
  <div
    use:portal={anchor.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    use:anchoredPopover={{ anchor, horizontalAlign: "end", onOutside: onClose }}
    class="surface-floating surface-floating-body fixed z-90 w-floating"
    role="dialog"
    aria-label={t("collaboration.share.title")}
    tabindex="-1"
    data-share-dialog-load-failure
    bind:this={failurePanel}
    onkeydown={(event) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      onClose();
    }}
  >
    <Notice
      message={t("common.viewLoadFailed", t("collaboration.share.title"))}
      onRetry={() => show(scope, true)}
      retryLabel={t("collaboration.share.retry")}
      copy={false}
      onDismiss={onClose}
    />
  </div>
{/if}
