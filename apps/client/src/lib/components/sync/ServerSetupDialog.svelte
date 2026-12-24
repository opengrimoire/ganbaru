<script lang="ts" module>
  /** What the dialog explains: only installing the server, or also printing its setup code. */
  export type ServerSetupMode = "install" | "setup";
</script>

<script lang="ts">
  import ConnectSourceTabs from "$lib/components/sync/devices/ConnectSourceTabs.svelte";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import StepsDialog from "$lib/components/ui/StepsDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    serverInstallSteps,
    type ServerSetupChoice,
    type ServerSetupStep,
  } from "$lib/sync/server-setup";
  import { SERVER_ARCHITECTURES } from "$lib/sync/server-update";
  import { smoothHeight, smoothSwapTiming, swapIn, swapOut } from "$lib/utils/smooth-swap";
  import ServerKindChoice from "./ServerKindChoice.svelte";
  import ServerSetupCodeSteps, { SERVER_SETUP_CODE_STEP_COUNT } from "./ServerSetupCodeSteps.svelte";

  /**
   * How to install a self-hosted server, step by step with the commands. The opener already asked what the server
   * runs with and prints its setup code, except in "setup" mode, which has no steps around it and does both here.
   */
  let {
    mode,
    choice = $bindable(),
    version,
    onClose,
  }: {
    mode: ServerSetupMode;
    choice: ServerSetupChoice;
    /** The release to download, or null when no version is known. */
    version: string | null;
    onClose: () => void;
  } = $props();

  const ID_PREFIX = "server-setup";
  const DOWNLOAD_ID = `${ID_PREFIX}-download`;
  const { t } = getLocalization();
  const swap = smoothSwapTiming();
  let architectureTabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let address = $state("");

  const { role, kind, architecture } = $derived(choice);
  const title = $derived.by((): string => {
    switch (mode) {
      case "install": return t(`sync.serverSetup.kind.${kind}.installTitle`);
      case "setup": return t("sync.serverSetup.title");
    }
  });
  const architectures = $derived(
    SERVER_ARCHITECTURES.map((id) => ({ id, label: t(`sync.serverUpdate.architectures.${id}`) })),
  );
  const installSteps = $derived(serverInstallSteps(kind, { role, version, architecture }));
  const total = $derived(installSteps.length + (mode === "setup" ? SERVER_SETUP_CODE_STEP_COUNT : 0));
</script>

{#snippet stepBody(step: ServerSetupStep)}
  <div class="min-w-0 flex-1 pt-0.5 pb-4">
    <p class="text-sm leading-5 text-foreground">
      {#if step.id === "binaryDownload"}
        {t("sync.serverSetup.steps.binaryDownload")}
        <ConnectSourceTabs
          bind:this={architectureTabs}
          sources={architectures}
          active={architecture}
          idPrefix={`${ID_PREFIX}-architecture`}
          panelId={DOWNLOAD_ID}
          onChoose={(next) => { choice = { ...choice, architecture: next }; }}
        />
      {:else}
        {t(`sync.serverSetup.steps.${step.id}`)}
      {/if}
    </p>
    <div id={step.id === "binaryDownload" ? DOWNLOAD_ID : undefined} class="mt-2">
      <CommandBox command={step.command} />
    </div>
  </div>
{/snippet}

{#snippet kindChoice()}
  <ServerKindChoice bind:value={choice.kind} />
{/snippet}

<StepsDialog
  {title}
  layer="second"
  size="wide"
  intro={mode === "setup" ? kindChoice : undefined}
  routeKey={(event) => architectureTabs?.handleKeydown(event) ?? false}
  {onClose}
>
  <div {@attach smoothHeight(swap)}>
    <div class="relative">
      {#key kind}
        <ol in:swapIn={swap} out:swapOut={swap} class="flex flex-col">
          {#each installSteps as step, index (step.id)}
            <NumberedStep number={index + 1} {total}>{@render stepBody(step)}</NumberedStep>
          {/each}
          {#if mode === "setup"}
            <ServerSetupCodeSteps first={installSteps.length + 1} {total} {kind} {role} bind:address />
          {/if}
        </ol>
      {/key}
    </div>
  </div>
</StepsDialog>
