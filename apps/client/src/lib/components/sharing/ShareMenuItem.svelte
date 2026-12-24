<!--
  @component
  The Share item of a row's action menu. It reads the item's access when the menu opens and shows only where this
  device can share the item; a failed read shows its message with a retry in place of the item.
-->
<script lang="ts">
  import Share2 from "@lucide/svelte/icons/share-2";
  import { untrack } from "svelte";
  import { loadScopeAccess, normalizeCollaborationError, type ScopeRef } from "$lib/api/collaboration";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { beginAccessRead, IDLE_ACCESS_READ, settleAccessRead, shareEntryView, type AccessRead } from "./access-read";

  let {
    scope,
    onShare,
  }: {
    scope: ScopeRef;
    /** Opens the Share dialog; the menu closes first, so the caller hosts the dialog. */
    onShare: () => void;
  } = $props();

  const { t } = getLocalization();
  let read = $state<AccessRead>(IDLE_ACCESS_READ);
  let nextToken = 0;

  /** Reads the access of `target`; resolves whether this read landed an answer, for the retry feedback. */
  function load(target: ScopeRef): Promise<boolean> {
    const token = ++nextToken;
    read = beginAccessRead(read, target, token);
    return loadScopeAccess(target).then(
      (access) => {
        read = settleAccessRead(read, target, token, { ok: true, access });
        return read.phase === "loaded";
      },
      (error: unknown) => {
        read = settleAccessRead(read, target, token, { ok: false, code: normalizeCollaborationError(error).code });
        return false;
      },
    );
  }

  $effect(() => {
    const target: ScopeRef = { kind: scope.kind, rootKey: scope.rootKey };
    untrack(() => void load(target));
  });

  const view = $derived(shareEntryView(read));
</script>

{#if view.showButton}
  <button class="menu-item" type="button" data-share-menu-item onclick={onShare}>
    <Share2 />
    <span>{t("collaboration.share.title")}</span>
  </button>
{:else if view.failure !== null}
  <Notice
    class="p-2"
    message={t(`collaboration.share.error.${view.failure}`)}
    onRetry={() => load(scope)}
    retryLabel={t("collaboration.share.retry")}
    copy={false}
  />
{/if}
