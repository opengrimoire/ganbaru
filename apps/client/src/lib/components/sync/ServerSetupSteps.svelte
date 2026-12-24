<script lang="ts">
  import type { Snippet } from "svelte";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { getLocalization, type TranslationKey } from "$lib/i18n/translator.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import {
    DEFAULT_SERVER_VPN,
    SERVER_ADDRESS_COMMANDS,
    serverInstallSteps,
    serverSetupCodeCommand,
    type ServerReach,
    type ServerSetupChoice,
    type ServerVpn,
  } from "$lib/sync/server-setup";
  import { SERVER_ARCHITECTURES, type ServerRole } from "$lib/sync/server-update";
  import ConnectSourceTabs from "./devices/ConnectSourceTabs.svelte";
  import ServerKindChoice from "./ServerKindChoice.svelte";
  import ServerPlaceChoice from "./ServerPlaceChoice.svelte";
  import ServerReachChoice from "./ServerReachChoice.svelte";
  import ServerVpnChoice from "./ServerVpnChoice.svelte";

  /**
   * The numbered steps toward a server's setup code: say where the server runs and with what, run the commands that
   * install it, and print the code for its address. The answers decide the commands, so the number of steps follows
   * them.
   */
  let {
    roles,
    choice = $bindable(),
    installed = false,
    disabled = false,
    mobile = false,
    enterCode,
  }: {
    /** The roles the server can run as here, the recommended one first. The place is asked only when there are several. */
    roles: readonly ServerRole[];
    choice: ServerSetupChoice;
    /** Whether the server already runs, so the steps skip installing it. */
    installed?: boolean;
    disabled?: boolean;
    /** Whether this is a phone, where text fields are taller. */
    mobile?: boolean;
    /** The last step, for a screen that takes the code. */
    enterCode?: Snippet;
  } = $props();

  /** The kind of address each server usually has, which reads the same in every language. */
  const EXAMPLE_ADDRESSES: Record<ServerReach | "relay", string> = { home: "192.168.1.20", anywhere: "100.101.102.103", relay: "203.0.113.20" };
  /** What to do in each VPN before the server has an address there. */
  const VPN_STEPS = {
    netbird: ["sync.serverSetup.steps.connectVpn.netbird", "sync.serverSetup.steps.keepVpnSignedIn.netbird"],
    tailscale: ["sync.serverSetup.steps.connectVpn.tailscale", "sync.serverSetup.steps.keepVpnSignedIn.tailscale"],
    headscale: ["sync.serverSetup.steps.connectVpn.headscale"],
    wireguard: ["sync.serverSetup.steps.connectVpn.wireguard"],
    other: ["sync.serverSetup.steps.connectVpn.other"],
  } as const satisfies Record<ServerVpn, readonly TranslationKey[]>;
  const id = $props.id();
  const { t } = getLocalization();
  const sync = getSync();
  let reach = $state<ServerReach>("home");
  let vpn = $state<ServerVpn>(DEFAULT_SERVER_VPN);
  let address = $state("");
  let architectureTabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);

  const architectures = $derived(
    SERVER_ARCHITECTURES.map((architecture) => ({ id: architecture, label: t(`sync.serverUpdate.architectures.${architecture}`) })),
  );
  const installSteps = $derived(
    installed
      ? []
      : serverInstallSteps(choice.kind, {
          role: choice.role,
          version: sync.status.builds.thisDevice?.appVersion ?? null,
          architecture: choice.architecture,
        }),
  );
  const kindStep = $derived(roles.length > 1 ? 2 : 1);
  /** Only a server at home has an address its owner may have to look up; a VPS provider shows a rented one. */
  const findsAddress = $derived(choice.role === "anchor");
  const usesVpn = $derived(findsAddress && reach === "anywhere");
  const vpnSteps = $derived(usesVpn ? VPN_STEPS[vpn] : []);
  /** The questions about the server, which come before every command. */
  const questions = $derived(kindStep + (findsAddress ? 1 : 0) + (usesVpn ? 1 : 0));
  /** Prints the address, unless no command can find it. */
  const addressCommand = $derived(findsAddress ? SERVER_ADDRESS_COMMANDS[usesVpn ? vpn : "home"] : null);
  const addressLabel = $derived(
    t(`sync.serverSetup.steps.address.${usesVpn && (vpn === "wireguard" || vpn === "other") ? vpn : choice.role}`),
  );
  const addressStep = $derived(questions + installSteps.length + vpnSteps.length + (addressCommand ? 1 : 0) + 1);
  const total = $derived(addressStep + (enterCode ? 2 : 1));

  /** Moves between the architectures for a modal that captures keys, and answers whether it claimed the key. */
  export function handleKeydown(event: KeyboardEvent): boolean {
    return architectureTabs?.handleKeydown(event) ?? false;
  }
</script>

<ol class="flex min-w-0 flex-col">
  {#if roles.length > 1}
    <NumberedStep number={1} {total}>
      <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerPlaceChoice {roles} {disabled} bind:value={choice.role} /></div>
    </NumberedStep>
  {/if}
  <NumberedStep number={kindStep} {total}>
    <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerKindChoice {installed} {disabled} bind:value={choice.kind} /></div>
  </NumberedStep>
  {#if findsAddress}
    <NumberedStep number={kindStep + 1} {total}>
      <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerReachChoice {disabled} bind:value={reach} /></div>
    </NumberedStep>
  {/if}
  {#if usesVpn}
    <NumberedStep number={questions} {total}>
      <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerVpnChoice {disabled} bind:value={vpn} /></div>
    </NumberedStep>
  {/if}
  {#each installSteps as step, index (step.id)}
    <NumberedStep number={questions + index + 1} {total}>
      <div class="min-w-0 flex-1 pt-0.5 pb-5">
        <p class="text-sm leading-5 text-foreground">
          {t(`sync.serverSetup.steps.${step.id}`)}
          {#if step.id === "binaryDownload"}
            <ConnectSourceTabs
              bind:this={architectureTabs}
              sources={architectures}
              active={choice.architecture}
              {disabled}
              idPrefix={`${id}-architecture`}
              panelId={`${id}-download`}
              onChoose={(architecture) => { choice.architecture = architecture; }}
            />
          {/if}
        </p>
        <div id={step.id === "binaryDownload" ? `${id}-download` : undefined} class="mt-2">
          <CommandBox command={step.command} />
        </div>
      </div>
    </NumberedStep>
  {/each}
  {#each vpnSteps as step, index (step)}
    <NumberedStep number={questions + installSteps.length + index + 1} {total}>
      <p class="min-w-0 flex-1 pt-0.5 pb-5 text-sm leading-5 text-foreground">{t(step)}</p>
    </NumberedStep>
  {/each}
  {#if addressCommand}
    <NumberedStep number={addressStep - 1} {total}>
      <div class="min-w-0 flex-1 pt-0.5 pb-5">
        <!-- Only the first command says where the commands run. -->
        <p class="text-sm leading-5 text-foreground">
          {installSteps.length > 0 ? t("sync.serverSetup.steps.findAddress.afterInstall") : t("sync.serverSetup.steps.findAddress.firstCommand")}
        </p>
        <CommandBox class="mt-2" command={addressCommand} />
      </div>
    </NumberedStep>
  {/if}
  <NumberedStep number={addressStep} {total}>
    <div class="min-w-0 flex-1 pt-0.5 pb-5">
      <label class="block text-sm leading-5 text-foreground" for={`${id}-address`}>{addressLabel}</label>
      <input
        id={`${id}-address`}
        class={["field mt-2 w-full px-3 font-mono text-sm", mobile ? "h-11" : "h-8"]}
        type="text"
        dir="ltr"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder={EXAMPLE_ADDRESSES[findsAddress ? reach : "relay"]}
        data-server-address
        {disabled}
        bind:value={address}
      />
    </div>
  </NumberedStep>
  <NumberedStep number={addressStep + 1} {total}>
    <div class="min-w-0 flex-1 pt-0.5 pb-5">
      <p class="text-sm leading-5 text-foreground">{t("sync.serverSetup.steps.setupCode")}</p>
      <CommandBox class="mt-2" command={serverSetupCodeCommand(choice.kind, choice.role, address)} />
    </div>
  </NumberedStep>
  {#if enterCode}
    <NumberedStep number={total} {total}>{@render enterCode()}</NumberedStep>
  {/if}
</ol>
