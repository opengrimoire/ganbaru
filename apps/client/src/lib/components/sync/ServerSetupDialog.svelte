<script lang="ts" module>
  /** What the dialog explains: installing the server, printing the setup code of one that runs, or both. */
  export type ServerSetupMode = "install" | "code" | "setup";
</script>

<script lang="ts">
  import ConnectSourceTabs from "$lib/components/sync/devices/ConnectSourceTabs.svelte";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import StepsDialog from "$lib/components/ui/StepsDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    serverInstallSteps,
    serverSetupCodeStep,
    serverSetupSteps,
    type ServerSetupChoice,
    type ServerSetupStep,
  } from "$lib/sync/server-setup";
  import { SERVER_ARCHITECTURES } from "$lib/sync/server-update";
  import { smoothHeight, smoothSwapTiming, swapIn, swapOut } from "$lib/utils/smooth-swap";
  import ServerKindChoice from "./ServerKindChoice.svelte";

  /**
   * How to install a self-hosted server, print its setup code, or both, step by step with the commands. The opener
   * already asked what the server runs with, except in "setup" mode, which has no steps before it and asks here.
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
      case "code": return t("sync.serverSetup.codeTitle");
      case "setup": return t("sync.serverSetup.title");
    }
  });
  const architectures = $derived(
    SERVER_ARCHITECTURES.map((id) => ({ id, label: t(`sync.serverUpdate.architectures.${id}`) })),
  );
  const steps = $derived.by((): ServerSetupStep[] => {
    const target = { role, version, architecture, address };
    switch (mode) {
      case "install": return serverInstallSteps(kind, target);
      case "code": return [serverSetupCodeStep(kind, target)];
      case "setup": return serverSetupSteps(kind, target);
    }
  });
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
    {#if step.id === "setupCode"}
      <input
        class="field mt-2 w-full px-3 text-sm"
        type="text"
        dir="ltr"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder={t("sync.serverSetup.address")}
        aria-label={t("sync.serverSetup.address")}
        bind:value={address}
      />
    {/if}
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
  {#if mode === "code"}
    {#each steps as step (step.id)}{@render stepBody(step)}{/each}
  {:else}
    <div {@attach smoothHeight(swap)}>
      <div class="relative">
        {#key kind}
          <ol in:swapIn={swap} out:swapOut={swap} class="flex flex-col">
            {#each steps as step, index (step.id)}
              <NumberedStep number={index + 1} total={steps.length}>{@render stepBody(step)}</NumberedStep>
            {/each}
          </ol>
        {/key}
      </div>
    </div>
  {/if}
</StepsDialog>
