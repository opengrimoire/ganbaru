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
  import { SERVER_ARCHITECTURES, SERVER_INSTALL_KINDS, type ServerRole } from "$lib/sync/server-update";
  import { smoothHeight, smoothSwapTiming, swapIn, swapOut } from "$lib/utils/smooth-swap";

  /**
   * How to install a self-hosted server, print its setup code, or both, step by step with the commands. The machine,
   * the kind of install, and the processor are inline choices that switch the steps in place. The machine decides the
   * role: a server the user owns runs as an anchor, and a rented one as a relay, which cannot read the vault.
   */
  let {
    roles,
    mode,
    choice = $bindable(),
    version,
    onClose,
  }: {
    /** The roles the opener can use, the recommended one first; with one the dialog offers no choice. */
    roles: readonly ServerRole[];
    mode: ServerSetupMode;
    choice: ServerSetupChoice;
    /** The release to download, or null when no version is known. */
    version: string | null;
    onClose: () => void;
  } = $props();

  type TabKeys = { handleKeydown: (event: KeyboardEvent) => boolean };

  const ID_PREFIX = "server-setup";
  const PANEL_ID = `${ID_PREFIX}-steps`;
  const { t } = getLocalization();
  const swap = smoothSwapTiming();
  let roleTabs = $state<TabKeys | null>(null);
  let kindTabs = $state<TabKeys | null>(null);
  let architectureTabs = $state<TabKeys | null>(null);
  let address = $state("");

  const { role, kind, architecture } = $derived(choice);
  const roleTabItems = $derived(
    roles.map((id) =>
      id === "relay"
        ? { id, label: t("sync.serverSetup.machines.relay"), lead: t("sync.serverSetup.machines.relayLead") }
        : { id, label: t("sync.serverSetup.machines.anchor") },
    ),
  );
  const kindTabItems = $derived(
    SERVER_INSTALL_KINDS.map((id) =>
      id === "binary"
        ? { id, label: t("sync.serverUpdate.kinds.binary"), lead: t("sync.serverUpdate.kinds.binaryLead") }
        : { id, label: t(`sync.serverUpdate.kinds.${id}`) },
    ),
  );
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

  function routeKey(event: KeyboardEvent): boolean {
    return [roleTabs, kindTabs, architectureTabs].some((tabs) => tabs?.handleKeydown(event) ?? false);
  }
</script>

{#snippet title()}
  {mode === "code" ? t("sync.serverSetup.codeTitle") : t("sync.serverSetup.title")}
  {#if roles.length > 1}
    {t("sync.serverSetup.on")}
    <ConnectSourceTabs
      bind:this={roleTabs}
      sources={roleTabItems}
      active={role}
      idPrefix={`${ID_PREFIX}-role`}
      panelId={PANEL_ID}
      onChoose={(next) => { choice = { ...choice, role: next }; }}
    />
  {/if}
  {t("sync.serverSetup.with")}
  <ConnectSourceTabs
    bind:this={kindTabs}
    sources={kindTabItems}
    active={kind}
    idPrefix={`${ID_PREFIX}-kind`}
    panelId={PANEL_ID}
    onChoose={(next) => { choice = { ...choice, kind: next }; }}
  />
{/snippet}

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
          panelId={`${PANEL_ID}-download`}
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
    <div id={step.id === "binaryDownload" ? `${PANEL_ID}-download` : undefined} class="mt-2">
      <CommandBox command={step.command} />
    </div>
  </div>
{/snippet}

{#snippet about()}
  <p class="text-[0.8rem] leading-5 text-muted-foreground">{t(`sync.serverSetup.about.${role}`)}</p>
{/snippet}

<StepsDialog {title} layer="second" size="wide" intro={mode !== "code" && roles.length > 1 ? about : undefined} {routeKey} {onClose}>
  <div {@attach smoothHeight(swap)}>
    <div id={PANEL_ID} role="tabpanel" aria-labelledby={`${ID_PREFIX}-kind-${kind}`} class="relative">
      {#if mode === "code"}
        {#each steps as step (step.id)}{@render stepBody(step)}{/each}
      {:else}
        {#key kind}
          <ol in:swapIn={swap} out:swapOut={swap} class="flex flex-col">
            {#each steps as step, index (step.id)}
              <NumberedStep number={index + 1} total={steps.length}>{@render stepBody(step)}</NumberedStep>
            {/each}
          </ol>
        {/key}
      {/if}
    </div>
  </div>
</StepsDialog>
