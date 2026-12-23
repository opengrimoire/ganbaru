<script lang="ts">
  import ConnectSourceTabs from "$lib/components/sync/devices/ConnectSourceTabs.svelte";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { isLocalServerAddress, serverDeliveryPort } from "$lib/sync/server-delivery";
  import { DEFAULT_SERVER_INSTALL_KIND, SERVER_INSTALL_KINDS, type ServerInstallKind } from "$lib/sync/server-update";
  import { smoothHeight, smoothSwapTiming, swapIn, swapOut } from "$lib/utils/smooth-swap";

  /**
   * What a full copy needs before it delivers to other people: the address they reach it at, and its open port. The
   * install kind is an inline choice that switches the commands in place.
   */
  let {
    address = $bindable(),
    field = $bindable(null),
    disabled,
    onEdited,
    onSubmit,
  }: {
    address: string;
    /** The address field, for the dialog to focus. */
    field?: HTMLInputElement | null;
    /** Whether the address is being used, so it cannot change. */
    disabled: boolean;
    onEdited: () => void;
    onSubmit: () => void;
  } = $props();

  const { t } = getLocalization();
  const swap = smoothSwapTiming();
  const id = $props.id();
  const kindPrefix = `${id}-kind`;
  const panelId = `${id}-port`;
  let kind = $state<ServerInstallKind>(DEFAULT_SERVER_INSTALL_KIND);
  let tabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);

  const kinds = $derived(
    SERVER_INSTALL_KINDS.map((entry) =>
      entry === "binary"
        ? { id: entry, label: t("sync.serverUpdate.kinds.binary"), lead: t("sync.serverUpdate.kinds.binaryLead") }
        : { id: entry, label: t(`sync.serverUpdate.kinds.${entry}`) },
    ),
  );
  const port = $derived(serverDeliveryPort(kind));
  const localAddress = $derived(isLocalServerAddress(address));

  /** Moves between the install kinds for a dialog that captures keys before them; answers whether it claimed the key. */
  export function handleKeydown(event: KeyboardEvent): boolean {
    return tabs?.handleKeydown(event) ?? false;
  }
</script>

<form class="flex min-w-0 flex-col gap-1.5" onsubmit={(event) => { event.preventDefault(); onSubmit(); }} aria-busy={disabled}>
  <label class="text-panel-detail text-muted-foreground" for={`${id}-address`}>{t("contacts.server.fullCopy.address")}</label>
  <input
    id={`${id}-address`}
    class="field w-full px-3 text-sm"
    type="text"
    dir="ltr"
    autocomplete="off"
    autocapitalize="off"
    spellcheck="false"
    aria-describedby={localAddress ? `${id}-local` : undefined}
    bind:value={address}
    bind:this={field}
    oninput={onEdited}
    {disabled}
  />
  {#if localAddress}
    <p id={`${id}-local`} class="text-panel-detail text-muted-foreground">{t("contacts.server.fullCopy.localAddress")}</p>
  {/if}
</form>
<div class="flex min-w-0 flex-col gap-1.5">
  <p class="text-panel-detail text-muted-foreground">
    {t("contacts.server.fullCopy.openPort")}
    <ConnectSourceTabs bind:this={tabs} sources={kinds} active={kind} idPrefix={kindPrefix} {panelId} onChoose={(next) => { kind = next; }} />
  </p>
  <div {@attach smoothHeight(swap)}>
    <div id={panelId} role="tabpanel" aria-labelledby={`${kindPrefix}-${kind}`} class="relative">
      {#key kind}
        <div in:swapIn={swap} out:swapOut={swap} class="flex min-w-0 flex-col gap-1.5">
          {#if port.publish !== null}<CommandBox command={port.publish} />{/if}
          {#if port.firewall !== null}
            <p class="text-panel-detail text-muted-foreground">{t("contacts.server.fullCopy.firewall")}</p>
            <CommandBox command={port.firewall} />
          {/if}
        </div>
      {/key}
    </div>
  </div>
</div>
