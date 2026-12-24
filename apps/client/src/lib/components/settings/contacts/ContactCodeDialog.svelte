<script lang="ts">
  import ImageDown from "@lucide/svelte/icons/image-down";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { saveCardImage } from "$lib/api/contacts";
  import ContactQr from "$lib/components/contacts/ContactQr.svelte";
  import SettingsPath from "$lib/components/settings/SettingsPath.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import ConnectSourceTabs from "$lib/components/sync/devices/ConnectSourceTabs.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import MaskedCodeCopy from "$lib/components/ui/MaskedCodeCopy.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import NumberedStep, { stepCenteredBlockClass } from "$lib/components/ui/NumberedStep.svelte";
  import StepsDialog from "$lib/components/ui/StepsDialog.svelte";
  import { renderQrPng } from "$lib/contacts/code-image";
  import { ownCodeProblem } from "$lib/contacts/presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { cn } from "$lib/utils";

  /** How another person adds this one: the steps on their device, and the code to scan or paste there. */
  let { onClose }: { onClose: () => void } = $props();

  type CodeView = "qr" | "text";
  type CodeAction =
    | { phase: "idle" }
    | { phase: "running" }
    | { phase: "done"; message: string }
    | { phase: "failed"; message: string };

  const IMAGE_FILE_NAME = "ganbaru-contact-card.png";
  const VIEW_TAB_PREFIX = "contact-code-mode";
  const VIEW_PANEL_ID = "contact-code-view";
  const canSaveImage = platformHasCapability(BUILD_PLATFORM_PROFILE, "storage.native-file-picker");
  const { t } = getLocalization();
  const contacts = getContacts();
  const preferences = getPreferences();
  let tabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let view = $state<CodeView>("qr");
  let action = $state<CodeAction>({ phase: "idle" });
  const card = $derived(contacts.card);
  const problem = $derived(ownCodeProblem(t, contacts));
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
      // The code's own place says why it is missing.
      action = { phase: "idle" };
    }
  }
</script>

<StepsDialog title={t("contacts.addContact.yourCode")} routeKey={(event) => tabs?.handleKeydown(event) ?? false} {onClose}>
  <ol class="flex flex-col">
    <NumberedStep number={1} total={3}>
      <p class="min-w-0 pt-0.5 pb-4 text-sm leading-5 text-foreground">{t("contacts.card.steps.install")}</p>
    </NumberedStep>
    <NumberedStep number={2} total={3}>
      <p class="min-w-0 pt-0.5 pb-4 text-sm leading-5 text-foreground">
        {t("contacts.card.steps.goTo")}
        <SettingsPath trail={[t("settings.section.contacts"), t("contacts.addContact.title")]} />
      </p>
    </NumberedStep>
    <NumberedStep number={3} total={3}>
      <div class="min-w-0 flex-1 pt-0.5">
        <p class="text-sm leading-5 text-foreground">
          <ConnectSourceTabs
            bind:this={tabs}
            sources={[
              { id: "qr", label: t("syncDevices.codeMode.scan") },
              { id: "text", label: t("syncDevices.codeMode.paste") },
            ]}
            active={view}
            idPrefix={VIEW_TAB_PREFIX}
            panelId={VIEW_PANEL_ID}
            onChoose={(next) => { view = next; }}
          />
          {t("syncDevices.codeMode.pairingCode")}
        </p>
        <div id={VIEW_PANEL_ID} role="tabpanel" aria-labelledby={`${VIEW_TAB_PREFIX}-${view}`} class={cn("mt-4", stepCenteredBlockClass)}>
          <div class="grid w-full max-w-72 justify-items-center gap-3">
            {#if card !== null}
              {#if view === "qr"}
                <ContactQr matrix={card.qr} label={t("contacts.card.qrLabel", preferences.profileDisplayName || t("contacts.you"))} class="w-full" />
              {:else}
                <MaskedCodeCopy text={card.text} />
              {/if}
              <p class="text-center text-[0.8rem] leading-5 text-muted-foreground">
                {t("contacts.card.verificationLabel")}
                <span class="font-mono font-semibold tracking-[0.2em] text-foreground tabular-nums">{card.verificationCode}</span>
              </p>
              {#if problem !== null}
                <p role="status" class="text-center text-[0.8rem] leading-5 text-muted-foreground">{problem}</p>
              {/if}
            {:else}
              <div class="grid aspect-square w-full place-items-center text-[0.8rem]">
                {#if problem !== null}
                  <Notice message={problem} onRetry={() => contacts.loadCard()} />
                {:else}
                  <Loading />
                {/if}
              </div>
            {/if}
          </div>
        </div>
      </div>
    </NumberedStep>
  </ol>
  <p class={["mt-3 min-h-lh text-center text-[0.8rem] leading-5 wrap-break-word", action.phase === "failed" ? "text-destructive" : "text-muted-foreground"]} role="status">
    {action.phase === "done" || action.phase === "failed" ? action.message : ""}
  </p>
  {#snippet footer()}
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
  {/snippet}
</StepsDialog>
