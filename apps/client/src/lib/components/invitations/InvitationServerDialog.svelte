<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import ContactsDialog from "$lib/components/contacts/ContactsDialog.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Loading from "$lib/components/ui/Loading.svelte";
  import MaskedCodeInput from "$lib/components/ui/MaskedCodeInput.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
  import { isLocalServerAddress } from "$lib/sync/server-delivery";
  import { defaultServerSetupChoice } from "$lib/sync/server-setup";
  import ServerSetupButton from "$lib/components/sync/ServerSetupButton.svelte";
  import FullCopyDelivery from "./FullCopyDelivery.svelte";
  import {
    deliveryOffHost,
    mailboxErrorMessage,
    mailboxKept,
    mailboxRetryFor,
    mailboxSetupBusy,
    stoppedDeliveryHost,
    type MailboxSetupState,
    type VaultServerOffer,
  } from "./mailbox-setup";

  /**
   * Sets up the server invitations travel through, above whatever needed it. It offers the server the vault already
   * syncs through when this desktop can use it, and takes a setup code for any other. A server with a full copy that
   * does not deliver to other people yet first asks for the address they reach it at, on a screen of its own, which is
   * the only one while the mailbox already exists. Once set up it names the server and says what is left to do.
   */
  const { t } = getLocalization();
  const server = getInvitationServer();
  const fieldId = $props.id();
  /** A server only for invitations runs as a relay, wherever it is. */
  let newServer = $state(defaultServerSetupChoice("relay"));
  let code = $state("");
  let codeField = $state<HTMLInputElement | null>(null);
  let vaultButton = $state<HTMLButtonElement | null>(null);

  let addressField = $state<HTMLInputElement | null>(null);
  let delivery = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  /** The address of the full copy being turned on, or null on the first screen. A failed or running one stays open. */
  let address = $state(untrack(() => {
    const started = server.setup;
    return "request" in started && started.request.kind === "fullCopy" ? started.request.address : null;
  }));

  const setup = $derived(server.setup);
  const busy = $derived(mailboxSetupBusy(setup));
  /** The form stays while a create runs and while the read after it does, so the dialog changes once. */
  const settling = $derived(setup.phase === "creating" || (setup.phase === "loading" && setup.afterCreate !== null));
  const vaultServer = $derived("vaultServer" in setup ? setup.vaultServer : null);

  const failure = $derived(setup.phase === "createFailed" ? setup : null);
  /** Whether a mailbox exists and only the delivery of the vault's full copy is left to turn on. */
  const deliveryOnly = $derived.by(() => {
    if (setup.phase === "exists") return setup.created === null && deliveryOffHost(setup) !== null;
    if (setup.phase === "loading") return (setup.afterCreate?.before ?? null) !== null;
    return mailboxKept(setup);
  });
  const formShown = $derived(settling || deliveryOnly || setup.phase === "none" || setup.phase === "createFailed");
  /** The address on the delivery screen: the typed one, or on its own the one people used before, else the vault's. */
  const shownAddress = $derived(
    address ?? (deliveryOnly ? stoppedDeliveryHost(setup) ?? suggestedAddress(deliveryOffHost(setup) ?? "") : null),
  );
  const turningOn = $derived(
    shownAddress !== null && formShown && (settling || failure?.request.kind === "fullCopy" || vaultServer?.state === "off"),
  );
  const canSubmit = $derived(!busy && ((turningOn ? shownAddress : code) ?? "").trim().length > 0);

  /** `host`, the address the vault reaches its server at, or nothing when other people cannot reach it there. */
  function suggestedAddress(host: string): string {
    return isLocalServerAddress(host) ? "" : host;
  }

  function submit(event?: SubmitEvent): void {
    event?.preventDefault();
    if (!canSubmit) return;
    if (turningOn && shownAddress !== null) {
      address = shownAddress;
      void server.create({ kind: "fullCopy", address });
      return;
    }
    address = null;
    void server.create({ kind: "code", code });
  }

  async function chooseVaultServer(offer: VaultServerOffer): Promise<void> {
    if (offer.state === "ready") {
      address = null;
      await server.create({ kind: "vaultRelay" });
      return;
    }
    server.edited();
    address = suggestedAddress(offer.host);
    await tick();
    addressField?.focus();
  }

  async function backToChoice(): Promise<void> {
    server.edited();
    address = null;
    await tick();
    (vaultButton ?? codeField)?.focus();
  }

  /** The retry a create failure offers, or none when only a new code can help. */
  function retryFor(failed: Extract<MailboxSetupState, { phase: "createFailed" }>): (() => Promise<void>) | undefined {
    switch (mailboxRetryFor(failed.error)) {
      case "create":
        return () => server.create(failed.request);
      case "read":
        return server.read;
      case "none":
        return undefined;
    }
  }

  onMount(() => server.follow());
</script>

<ContactsDialog
  title={t("contacts.server.label")}
  description={turningOn ? t("contacts.server.fullCopy.description") : formShown ? t("contacts.server.description") : null}
  layer="second"
  initialFocus={addressField ?? vaultButton ?? codeField}
  cancelLabel={turningOn && !deliveryOnly ? t("common.back") : formShown ? t("common.cancel") : null}
  cancelDisabled={turningOn && busy}
  confirmLabel={formShown ? (settling ? t("contacts.server.settingUp") : t("contacts.server.setUp")) : setup.phase === "exists" ? t("contacts.server.done") : null}
  confirmDisabled={formShown && !canSubmit}
  onConfirm={() => { if (formShown) submit(); else server.closeDialog(); }}
  onCancel={turningOn && !deliveryOnly ? () => void backToChoice() : undefined}
  onClose={() => server.closeDialog()}
  routeKey={(event) => delivery?.handleKeydown(event) ?? false}
>
  {#if setup.phase === "exists" && !deliveryOnly}
    <div class="flex min-w-0 flex-col gap-1" role="status">
      <p class="min-w-0 wrap-break-word text-foreground">{t("contacts.server.ready", setup.relayAddress)}</p>
      {#if setup.created !== null && setup.created.before !== setup.relayAddress}<p class="text-muted-foreground">{t("contacts.server.shareAgain")}</p>{/if}
      {#if setup.created?.addressChecked === false}<p class="text-muted-foreground">{t("contacts.server.fullCopy.unchecked")}</p>{/if}
    </div>
  {:else if setup.phase === "loadFailed"}
    <Notice message={t("contacts.server.loadFailed")} onRetry={server.read} retryLabel={t("contacts.server.checkAgain")} copy={false} />
  {:else if !formShown}
    <Loading layout="inline" label={t("contacts.server.loading")} showLabel />
  {:else if turningOn}
    <FullCopyDelivery
      bind:this={delivery}
      bind:address={() => shownAddress ?? "", (next) => { address = next; }}
      bind:field={addressField}
      disabled={busy}
      onEdited={() => server.edited()}
      onSubmit={submit}
    />
    {@render failed()}
  {:else}
    {#if vaultServer !== null}
      <button
        type="button"
        class={[SETTINGS_SECONDARY_BUTTON_CLASS, "w-full"]}
        disabled={busy}
        bind:this={vaultButton}
        onclick={() => void chooseVaultServer(vaultServer)}
      >
        <span class="truncate">{t("contacts.server.useVaultServer", vaultServer.state === "ready" ? vaultServer.address : vaultServer.host)}</span>
      </button>
    {/if}
    <form class="flex min-w-0 flex-col gap-1.5" onsubmit={submit} aria-busy={busy}>
      <div class="flex items-center justify-between gap-3">
        <label class="text-panel-detail text-muted-foreground" for={fieldId}>
          {vaultServer === null ? t("contacts.server.codeLabel") : t("contacts.server.otherCodeLabel")}
        </label>
        <ServerSetupButton label={t("contacts.server.guide")} bind:choice={newServer} />
      </div>
      <MaskedCodeInput
        id={fieldId}
        class="field w-full px-3 font-mono text-sm"
        clearLabel={t("common.clearCode")}
        dir="ltr"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder={t("contacts.server.codePlaceholder")}
        bind:value={code}
        bind:input={codeField}
        oninput={() => server.edited()}
        disabled={busy}
      />
    </form>
    {@render failed()}
  {/if}
</ContactsDialog>

{#snippet failed()}
  {#if failure !== null}
    <Notice
      message={t(`contacts.server.error.${mailboxErrorMessage(failure.error, failure.request)}`)}
      onRetry={retryFor(failure)}
      retryLabel={mailboxRetryFor(failure.error) === "read" ? t("contacts.server.checkAgain") : t("contacts.server.retry")}
      copy={false}
    />
  {/if}
{/snippet}
