<script lang="ts">
  import { onMount, tick } from "svelte";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import ConnectSourceTabs from "$lib/components/sync/devices/ConnectSourceTabs.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import {
    DEFAULT_SERVER_INSTALL_KIND,
    SERVER_ARCHITECTURES,
    SERVER_INSTALL_KINDS,
    serverUpdateSteps,
    type ServerArchitecture,
    type ServerInstallKind,
    type ServerRole,
  } from "$lib/sync/server-update";
  import { smoothHeight, smoothSwapTiming, swapIn, swapOut } from "$lib/utils/smooth-swap";

  /**
   * The steps that update the vault's anchor server or relay, with their commands. The install kind in the title and
   * the processor in the download step are inline choices that switch the steps in place.
   */
  let {
    role,
    version,
    delivers,
    onClose,
  }: {
    role: ServerRole;
    /** The release the server should run, or null when no version is known. */
    version: string | null;
    /** Whether a server with a full copy also delivers to other people, whose port its container keeps. */
    delivers: boolean;
    onClose: () => void;
  } = $props();

  const KIND_TAB_PREFIX = "server-update-kind";
  const ARCHITECTURE_TAB_PREFIX = "server-update-architecture";
  const PANEL_ID = "server-update-steps";

  const { t } = getLocalization();
  const swap = smoothSwapTiming();
  let dialog = $state<HTMLDivElement | null>(null);
  let kindTabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let architectureTabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let kind = $state<ServerInstallKind>(DEFAULT_SERVER_INSTALL_KIND);
  let architecture = $state<ServerArchitecture>(SERVER_ARCHITECTURES[0]);

  const kinds = $derived(
    SERVER_INSTALL_KINDS.map((id) =>
      id === "binary"
        ? { id, label: t("sync.serverUpdate.kinds.binary"), lead: t("sync.serverUpdate.kinds.binaryLead") }
        : { id, label: t(`sync.serverUpdate.kinds.${id}`) },
    ),
  );
  const architectures = $derived(
    SERVER_ARCHITECTURES.map((id) => ({ id, label: t(`sync.serverUpdate.architectures.${id}`) })),
  );
  const steps = $derived(serverUpdateSteps(kind, { role, version, architecture, delivers }));

  // The modal layer captures keys before the controls see them, so it routes them here.
  function handleKeydown(event: KeyboardEvent): void {
    event.stopPropagation();
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (kindTabs?.handleKeydown(event) || architectureTabs?.handleKeydown(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog.querySelector<HTMLButtonElement>(`#${KIND_TAB_PREFIX}-${kind}`));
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
    aria-labelledby="server-update-title"
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
    onkeydown={handleKeydown}
  >
    <h2 id="server-update-title" class="mb-5 text-lg leading-8 font-semibold text-foreground">
      {role === "anchor" ? t("sync.serverUpdate.titleAnchor") : t("sync.serverUpdate.titleRelay")}
      <ConnectSourceTabs
        bind:this={kindTabs}
        sources={kinds}
        active={kind}
        idPrefix={KIND_TAB_PREFIX}
        panelId={PANEL_ID}
        onChoose={(next) => { kind = next; }}
      />
    </h2>

    <div {@attach smoothHeight(swap)}>
      <div id={PANEL_ID} role="tabpanel" aria-labelledby={`${KIND_TAB_PREFIX}-${kind}`} class="relative">
        {#key kind}
          <ol in:swapIn={swap} out:swapOut={swap} class="flex flex-col">
            {#each steps as step, index (step.id)}
              <NumberedStep number={index + 1} total={steps.length}>
                <div class="min-w-0 flex-1 pt-0.5 pb-4">
                  <p class="text-sm leading-5 text-foreground">
                    {#if step.id === "binaryDownload"}
                      {t("sync.serverUpdate.steps.binaryDownload")}
                      <ConnectSourceTabs
                        bind:this={architectureTabs}
                        sources={architectures}
                        active={architecture}
                        idPrefix={ARCHITECTURE_TAB_PREFIX}
                        panelId={`${PANEL_ID}-download`}
                        onChoose={(next) => { architecture = next; }}
                      />.
                    {:else}
                      {t(`sync.serverUpdate.steps.${step.id}`)}
                    {/if}
                  </p>
                  {#if step.command}
                    <div id={step.id === "binaryDownload" ? `${PANEL_ID}-download` : undefined} class="mt-2"><CommandBox command={step.command} /></div>
                  {/if}
                </div>
              </NumberedStep>
            {/each}
          </ol>
        {/key}
      </div>
    </div>

    <div class="mt-1 flex justify-end">
      <button
        type="button"
        class="inline-flex min-h-9 items-center justify-center rounded-md border border-border px-3 text-[0.8rem] font-medium hover:bg-accent"
        onclick={onClose}
      >
        {t("common.close")}
      </button>
    </div>
  </div>
</div>
