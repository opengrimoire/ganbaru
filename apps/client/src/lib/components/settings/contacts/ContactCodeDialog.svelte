<script lang="ts">
  import ImageDown from "@lucide/svelte/icons/image-down";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { saveCardImage } from "$lib/api/contacts";
  import OwnContactCode from "$lib/components/contacts/OwnContactCode.svelte";
  import SettingsDialog from "$lib/components/settings/SettingsDialog.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { renderQrPng } from "$lib/contacts/code-image";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getContacts } from "$lib/stores/contacts.svelte";

  /** The person's own contact code, with the ways to save it as an image and to replace it. */
  let { onClose }: { onClose: () => void } = $props();

  type CodeAction =
    | { phase: "idle" }
    | { phase: "running" }
    | { phase: "done"; message: string }
    | { phase: "failed"; message: string };

  const IMAGE_FILE_NAME = "ganbaru-contact-card.png";
  const canSaveImage = platformHasCapability(BUILD_PLATFORM_PROFILE, "storage.native-file-picker");
  const { t } = getLocalization();
  const contacts = getContacts();
  let action = $state<CodeAction>({ phase: "idle" });
  const card = $derived(contacts.card);
  const unavailable = $derived(card === null || action.phase === "running");

  /** Hands the QR code to the system save dialog. Closing that dialog without a file says nothing. */
  async function saveImage(): Promise<void> {
    if (card === null || unavailable) return;
    action = { phase: "running" };
    try {
      const saved = await saveCardImage(t("contacts.card.saveImageTitle"), IMAGE_FILE_NAME, renderQrPng(card.qr));
      action = saved ? { phase: "done", message: t("contacts.card.imageSaved") } : { phase: "idle" };
    } catch {
      action = { phase: "failed", message: t("contacts.card.saveFailed") };
    }
  }

  async function regenerate(): Promise<void> {
    if (unavailable) return;
    action = { phase: "running" };
    try {
      await contacts.regenerateCard();
      action = { phase: "done", message: t("contacts.card.regenerated") };
    } catch {
      // The code's own line says why it is missing.
      action = { phase: "idle" };
    }
  }
</script>

<SettingsDialog title={t("contacts.addContact.yourCode")} {onClose}>
  <div class="flex min-w-0 flex-col gap-3 px-1">
    <OwnContactCode titled />
    <div class="flex flex-wrap justify-center gap-2">
      {#if canSaveImage}
        <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} disabled={unavailable} onclick={() => void saveImage()}>
          <ImageDown size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
          {t("contacts.card.saveImage")}
        </button>
      {/if}
      <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} disabled={unavailable} onclick={() => void regenerate()}>
        <RefreshCw size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {t("contacts.card.regenerateAction")}
      </button>
    </div>
    <p class={["min-h-lh text-center text-panel-detail wrap-break-word", action.phase === "failed" ? "text-destructive" : "text-muted-foreground"]} role="status">
      {action.phase === "done" || action.phase === "failed" ? action.message : ""}
    </p>
  </div>
</SettingsDialog>
