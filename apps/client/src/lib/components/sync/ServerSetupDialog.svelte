<script lang="ts">
  import { untrack } from "svelte";
  import ConnectSourceTabs from "$lib/components/sync/devices/ConnectSourceTabs.svelte";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import StepsDialog from "$lib/components/ui/StepsDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { serverSetupCodeStep, serverSetupSteps, type ServerSetupStep } from "$lib/sync/server-setup";
  import {
    DEFAULT_SERVER_INSTALL_KIND,
    SERVER_ARCHITECTURES,
    SERVER_INSTALL_KINDS,
    type ServerArchitecture,
    type ServerInstallKind,
    type ServerRole,
  } from "$lib/sync/server-update";
  import { smoothHeight, smoothSwapTiming, swapIn, swapOut } from "$lib/utils/smooth-swap";

  /**
   * How to set up a self-hosted server, step by step with its commands, ending with the setup code Ganbaru asks for.
   * `code` shows only that last step, for a server that already runs. The role, the kind of install, and the
   * processor are inline choices that switch the steps in place.
   */
  let {
    roles,
    mode,
    version,
    onClose,
  }: {
    /** The roles the opener can use, the recommended one first; with one the dialog offers no choice. */
    roles: readonly ServerRole[];
    mode: "setup" | "code";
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
  let role = $state<ServerRole>(untrack(() => roles[0] ?? "anchor"));
  let kind = $state<ServerInstallKind>(DEFAULT_SERVER_INSTALL_KIND);
  let architecture = $state<ServerArchitecture>(SERVER_ARCHITECTURES[0]);
  let address = $state("");

  const roleTabItems = $derived(
    roles.map((id) => ({ id, label: t(`sync.serverSetup.roles.${id}`), lead: t(`sync.serverSetup.roles.${id}Lead`) })),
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
  const steps = $derived(
    mode === "code"
      ? [serverSetupCodeStep(kind, { role, address })]
      : serverSetupSteps(kind, { role, version, architecture, address }),
  );

  function routeKey(event: KeyboardEvent): boolean {
    return [roleTabs, kindTabs, architectureTabs].some((tabs) => tabs?.handleKeydown(event) ?? false);
  }
</script>

{#snippet title()}
  {mode === "code" ? t("sync.serverSetup.codeTitle") : t("sync.serverSetup.title")}
  {#if roles.length > 1}
    <ConnectSourceTabs
      bind:this={roleTabs}
      sources={roleTabItems}
      active={role}
      idPrefix={`${ID_PREFIX}-role`}
      panelId={PANEL_ID}
      onChoose={(next) => { role = next; }}
    />
  {:else}
    {t(`sync.serverSetup.roles.${role}Lead`)} {t(`sync.serverSetup.roles.${role}`)}
  {/if}
  {mode === "code" ? t("sync.serverSetup.installedWith") : t("sync.serverSetup.with")}
  <ConnectSourceTabs
    bind:this={kindTabs}
    sources={kindTabItems}
    active={kind}
    idPrefix={`${ID_PREFIX}-kind`}
    panelId={PANEL_ID}
    onChoose={(next) => { kind = next; }}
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
          onChoose={(next) => { architecture = next; }}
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

<StepsDialog {title} layer="second" size="wide" intro={mode === "setup" && roles.length > 1 ? about : undefined} {routeKey} {onClose}>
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
