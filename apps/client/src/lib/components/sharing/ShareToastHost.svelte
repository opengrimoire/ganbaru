<script lang="ts">
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import { formatDateLabel } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSharing, type ShareToast } from "$lib/stores/sharing.svelte";

  /**
   * Shows the sharing store's short confirmations, such as leaving a shared item, which closes the dialog that asked
   * for it. Each toast hides itself after a few seconds, as the Calendar save toasts do.
   */
  const TOAST_TIMEOUT_MS = 5_000;
  const localization = getLocalization();
  const { t } = localization;
  const sharing = getSharing();

  const toast = $derived(sharing.toast);

  function message(entry: ShareToast): string {
    switch (entry.kind) {
      case "left":
        return t("collaboration.share.toast.left", entry.title);
      case "codeCopied":
        return entry.expiresAt === null
          ? t("collaboration.share.toast.codeCopiedNoExpiry")
          : t("collaboration.share.toast.codeCopied", formatDateLabel(localization.locale, Date.parse(entry.expiresAt), { dateStyle: "medium", timeStyle: "short" }));
      case "ownershipOffered":
        return t("collaboration.share.toast.ownershipOffered", entry.name ?? t("collaboration.share.unknownPerson"));
      case "agentsRemoved":
        return t("collaboration.share.toast.agentsRemoved", entry.count);
    }
  }

  $effect(() => {
    if (toast === null) return;
    const id = toast.id;
    const timer = setTimeout(() => sharing.dismissToast(id), TOAST_TIMEOUT_MS);
    return () => clearTimeout(timer);
  });
</script>

{#if toast !== null}
  <ActionToast message={message(toast)} wrap onDismiss={() => sharing.dismissToast(toast.id)} />
{/if}
