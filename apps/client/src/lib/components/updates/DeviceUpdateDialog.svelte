<script lang="ts">
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import { onMount, tick } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import ConnectSourceTabs from "$lib/components/vault/handoff/ConnectSourceTabs.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { cn } from "$lib/utils";
  import { smoothHeight, smoothSwapTiming, swapIn, swapOut } from "$lib/utils/smooth-swap";
  import {
    DEVICE_PACKAGE_MANAGERS,
    deviceUpdateSteps,
    type DevicePackageManager,
    type DeviceUpdateKind,
  } from "./device-update";

  /**
   * The steps that update Ganbaru on another of the user's desktops or phones. A desktop's package manager is an inline
   * choice in its terminal step that switches the command in place.
   */
  let {
    kind,
    deviceName,
    releaseUrl,
    onClose,
  }: {
    kind: DeviceUpdateKind;
    deviceName: string;
    /** The page of the release the device should run, or null when none is known. */
    releaseUrl: string | null;
    onClose: () => void;
  } = $props();

  const MANAGER_TAB_PREFIX = "device-update-manager";
  const COMMAND_ID = "device-update-command";

  const { t } = getLocalization();
  const swap = smoothSwapTiming();
  let dialog = $state<HTMLDivElement | null>(null);
  let managerTabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let manager = $state<DevicePackageManager>(DEVICE_PACKAGE_MANAGERS[0]);

  const managers = $derived(
    DEVICE_PACKAGE_MANAGERS.map((id) => ({ id, label: t(`updates.deviceUpdate.managers.${id}`) })),
  );
  const steps = $derived(deviceUpdateSteps(kind, manager, releaseUrl));

  async function openRelease(url: string): Promise<void> {
    try {
      await openUrl(url);
    } catch (error: unknown) {
      console.error("Failed to open the release page:", error);
    }
  }

  // The modal layer captures keys before the controls see them, so it routes them here.
  function handleKeydown(event: KeyboardEvent): void {
    event.stopPropagation();
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (managerTabs?.handleKeydown(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog.querySelector<HTMLButtonElement>("[data-close]"));
    });
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fixed inset-0 z-90 flex items-center justify-center p-4" onclick={onClose}>
  <div class="surface-backdrop absolute inset-0"></div>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={dialog}
    class="relative z-10 max-h-full w-full max-w-md overflow-y-auto surface-dialog px-5 py-5 outline-none sm:px-8"
    role="dialog"
    aria-modal="true"
    aria-labelledby="device-update-title"
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
    onkeydown={handleKeydown}
  >
    <h2 id="device-update-title" class="mb-5 truncate text-lg leading-8 font-semibold text-foreground">
      {t("updates.deviceUpdate.title", deviceName)}
    </h2>

    <ol class="flex flex-col">
      {#each steps as step, index (step.id)}
        <NumberedStep number={index + 1} total={steps.length}>
          <div class="min-w-0 flex-1 pt-0.5 pb-4">
            <p class="text-sm leading-5 text-foreground">
              {#if step.id === "packageCommand"}
                {t("updates.deviceUpdate.steps.packageCommand")}
                <ConnectSourceTabs
                  bind:this={managerTabs}
                  sources={managers}
                  active={manager}
                  idPrefix={MANAGER_TAB_PREFIX}
                  panelId={COMMAND_ID}
                  onChoose={(next) => { manager = next; }}
                />.
              {:else}
                {t(`updates.deviceUpdate.steps.${step.id}`)}
              {/if}
            </p>
            {#if step.id === "packageCommand"}
              <div {@attach smoothHeight(swap)} class="mt-2">
                <div id={COMMAND_ID} role="tabpanel" aria-labelledby={`${MANAGER_TAB_PREFIX}-${manager}`} class="relative">
                  {#key manager}
                    <div in:swapIn={swap} out:swapOut={swap}><CommandBox command={step.command} /></div>
                  {/key}
                </div>
              </div>
            {:else if step.id === "downloadApk" && step.url}
              {@const url = step.url}
              <button type="button" class={cn(SETTINGS_SECONDARY_BUTTON_CLASS, "mt-2 gap-1.5")} onclick={() => void openRelease(url)}>
                <ExternalLink size={13} aria-hidden="true" />{t("updates.deviceUpdate.openRelease")}
              </button>
            {/if}
          </div>
        </NumberedStep>
      {/each}
    </ol>

    <div class="mt-1 flex justify-end">
      <button
        type="button"
        data-close
        class="inline-flex min-h-9 items-center justify-center rounded-md border border-border px-3 text-[0.8rem] font-medium hover:bg-accent"
        onclick={onClose}
      >
        {t("common.close")}
      </button>
    </div>
  </div>
</div>
