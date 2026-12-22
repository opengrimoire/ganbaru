<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import ContactsDialog from "$lib/components/contacts/ContactsDialog.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Loading from "$lib/components/ui/Loading.svelte";
  import MaskedCodeInput from "$lib/components/ui/MaskedCodeInput.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
  import { MAILBOX_GUIDE_URL } from "$lib/sync/server";
  import { mailboxErrorMessage, mailboxRetryFor, mailboxSetupBusy, type MailboxSetupState } from "./mailbox-setup";

  /**
   * Sets up the server invitations travel through, above whatever needed it. It offers the server the vault already
   * syncs through when this desktop can use it, and takes a setup code for any other. Once set up it names the server
   * and says what is left to do.
   */
  const { t } = getLocalization();
  const server = getInvitationServer();
  const fieldId = $props.id();
  let code = $state("");
  let codeField = $state<HTMLInputElement | null>(null);
  let vaultButton = $state<HTMLButtonElement | null>(null);

  const setup = $derived(server.setup);
  const busy = $derived(mailboxSetupBusy(setup));
  /** The form stays while a create runs and while the read after it does, so the dialog changes once. */
  const settling = $derived(setup.phase === "creating" || (setup.phase === "loading" && setup.afterCreate));
  const vaultRelay = $derived("vaultRelay" in setup ? setup.vaultRelay : null);
  const failure = $derived(setup.phase === "createFailed" ? setup : null);
  const formShown = $derived(settling || setup.phase === "none" || setup.phase === "createFailed");
  const canSubmit = $derived(!busy && code.trim().length > 0);

  async function openGuide(): Promise<void> {
    try {
      await openUrl(MAILBOX_GUIDE_URL);
    } catch (cause: unknown) {
      console.warn("the invitation server guide could not be opened", cause);
    }
  }

  function submit(event?: SubmitEvent): void {
    event?.preventDefault();
    if (canSubmit) void server.create({ kind: "code", code });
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
  description={formShown ? t("contacts.server.description") : null}
  layer="second"
  initialFocus={vaultButton ?? codeField}
  cancelLabel={formShown ? t("common.cancel") : null}
  confirmLabel={formShown ? (settling ? t("contacts.server.settingUp") : t("contacts.server.setUp")) : setup.phase === "exists" ? t("contacts.server.done") : null}
  confirmDisabled={formShown && !canSubmit}
  onConfirm={() => { if (formShown) submit(); else server.closeDialog(); }}
  onClose={() => server.closeDialog()}
>
  {#if setup.phase === "exists"}
    <div class="flex min-w-0 flex-col gap-1" role="status">
      <p class="min-w-0 wrap-break-word text-foreground">{t("contacts.server.ready", setup.relayAddress)}</p>
      {#if setup.created}<p class="text-muted-foreground">{t("contacts.server.shareAgain")}</p>{/if}
    </div>
  {:else if setup.phase === "loadFailed"}
    <Notice message={t("contacts.server.loadFailed")} onRetry={server.read} retryLabel={t("contacts.server.checkAgain")} copy={false} />
  {:else if !formShown}
    <Loading layout="inline" label={t("contacts.server.loading")} showLabel />
  {:else}
    {#if vaultRelay !== null}
      <button
        type="button"
        class={[SETTINGS_SECONDARY_BUTTON_CLASS, "w-full"]}
        disabled={busy}
        bind:this={vaultButton}
        onclick={() => void server.create({ kind: "vaultRelay" })}
      >
        <span class="truncate">{t("contacts.server.useVaultServer", vaultRelay)}</span>
      </button>
    {/if}
    <form class="flex min-w-0 flex-col gap-1.5" onsubmit={submit} aria-busy={busy}>
      <div class="flex items-baseline justify-between gap-3">
        <label class="text-panel-detail text-muted-foreground" for={fieldId}>
          {vaultRelay === null ? t("contacts.server.codeLabel") : t("contacts.server.otherCodeLabel")}
        </label>
        <button type="button" class="row-text-action" onclick={() => void openGuide()}>{t("contacts.server.guide")}</button>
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
    {#if failure !== null}
      <Notice
        message={t(`contacts.server.error.${mailboxErrorMessage(failure.error, failure.request)}`)}
        onRetry={retryFor(failure)}
        retryLabel={mailboxRetryFor(failure.error) === "read" ? t("contacts.server.checkAgain") : t("contacts.server.retry")}
        copy={false}
      />
    {/if}
  {/if}
</ContactsDialog>
