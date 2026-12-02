<script lang="ts">
  import ScanLine from "@lucide/svelte/icons/scan-line";
  import X from "@lucide/svelte/icons/x";
  import { decodeContactCardQr, normalizeContactsError, parseContactCard, type ContactsErrorCode, type ParsedContactCard } from "$lib/api/contacts";
  import MobilePairingScanner from "$lib/components/vault/handoff/MobilePairingScanner.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { trustKindForDuration } from "$lib/contacts/trust";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { cn } from "$lib/utils";
  import ContactsDialog from "./ContactsDialog.svelte";
  import PersonAvatar from "./PersonAvatar.svelte";
  import PersonNameLines from "./PersonNameLines.svelte";

  /**
   * Adds a contact from a pasted code or a scanned card. The card is parsed natively as soon as it is typed so the
   * other person's name and verification code appear before the request leaves, and the request carries the trust
   * defaults from Settings so acceptance on the other side needs nothing more from here.
   */
  let {
    layer = "first",
    onClose,
    onSent,
  }: {
    layer?: "first" | "second";
    onClose: () => void;
    /** Runs after a request left this device, before the dialog closes. */
    onSent?: () => void;
  } = $props();

  const PARSE_DEBOUNCE_MS = 250;
  const { t } = getLocalization();
  const contacts = getContacts();
  const preferences = getPreferences();
  const launcher = getSettingsLauncher();
  const canScan = BUILD_PLATFORM_PROFILE.shell === "mobile";
  let codeInput = $state<HTMLTextAreaElement | null>(null);
  /** What reading a code found, kept with the code so it never describes a code typed since. */
  type ParseOutcome =
    | { code: string; status: "parsed"; card: ParsedContactCard }
    | { code: string; status: "invalid"; error: ContactsErrorCode };

  let code = $state("");
  let parseOutcome = $state.raw<ParseOutcome | null>(null);
  /** The failed send, with the code it sent, so a failure for an edited code never shows. */
  let sendFailure = $state.raw<{ code: string; error: ContactsErrorCode } | null>(null);
  let sending = $state(false);
  let scanning = $state(false);
  let scanFailed = $state(false);
  let parseTimer: ReturnType<typeof setTimeout> | null = null;
  let parseSequence = 0;

  const trimmedCode = $derived(code.trim());
  const currentParse = $derived(parseOutcome?.code === trimmedCode ? parseOutcome : null);
  const parsed = $derived(currentParse?.status === "parsed" ? currentParse.card : null);
  const parseError = $derived(currentParse?.status === "invalid" ? currentParse.error : null);
  const sendError = $derived(sendFailure?.code === trimmedCode ? sendFailure.error : null);
  /** Why the parsed card cannot be sent to, independent of delivery. */
  const blocker = $derived.by(() => {
    if (!parsed) return null;
    if (parsed.isSelf) return t("contacts.addContact.self");
    if (parsed.existingState === "active") return t("contacts.addContact.alreadyContact");
    if (parsed.existingState === "blocked") return t("contacts.addContact.blocked");
    if (parsed.pendingSent) return t("contacts.addContact.pending");
    if (!parsed.hasEndpoint) return t("contacts.addContact.noEndpoint");
    return null;
  });
  const message = $derived.by(() => {
    if (sendError) return describeSendError(sendError);
    if (parseError) return t("contacts.addContact.invalid");
    if (scanFailed) return t("contacts.addContact.scanFailed");
    return blocker;
  });
  const canSend = $derived(parsed !== null && blocker === null && !sending);

  $effect(() => {
    const text = trimmedCode;
    if (parseTimer) clearTimeout(parseTimer);
    parseTimer = null;
    sendFailure = null;
    scanFailed = false;
    const sequence = ++parseSequence;
    if (!text) return;
    parseTimer = setTimeout(() => {
      parseTimer = null;
      void parseContactCard(text)
        .then((card) => {
          if (sequence === parseSequence) parseOutcome = { code: text, status: "parsed", card };
        })
        .catch((cause: unknown) => {
          if (sequence === parseSequence) parseOutcome = { code: text, status: "invalid", error: normalizeContactsError(cause).code };
        });
    }, PARSE_DEBOUNCE_MS);
    return () => {
      if (parseTimer) clearTimeout(parseTimer);
      parseTimer = null;
    };
  });

  function describeSendError(error: ContactsErrorCode): string {
    switch (error) {
      case "invalid_card":
        return t("contacts.addContact.invalid");
      case "card_revoked":
        return t("contacts.addContact.revoked");
      case "recipient_unreachable":
        return t("contacts.addContact.unreachable");
      case "mailbox_full":
        return t("contacts.addContact.mailboxFull");
      case "own_mailbox_missing":
        return t("contacts.addContact.ownMailboxMissing");
      case "key_unavailable":
        return t("contacts.card.keyPending");
      case "identity_unavailable":
        return t("contacts.addContact.identityPending");
      case "profile_incomplete":
        return t("contacts.card.profileIncomplete");
      default:
        return t("contacts.addContact.failed");
    }
  }

  /** Whether sending the same code again can succeed, and nothing else has to change first. */
  function canResend(error: ContactsErrorCode): boolean {
    switch (error) {
      case "invalid_card":
      case "card_revoked":
      case "own_mailbox_missing":
      case "identity_unavailable":
      case "profile_incomplete":
        return false;
      default:
        return true;
    }
  }

  function setUpMailbox(): void {
    onClose();
    launcher.open("contacts", { contactsTab: "invitations" });
  }

  /** Sends again and keeps the failure on screen meanwhile; resolves false when it failed again. */
  async function resend(): Promise<boolean> {
    await deliver();
    return sendFailure === null;
  }

  async function send(): Promise<void> {
    sendFailure = null;
    await deliver();
  }

  async function deliver(): Promise<void> {
    if (!canSend) return;
    const sentCode = trimmedCode;
    sending = true;
    try {
      await contacts.sendRequest(sentCode, {
        inviteTrust: trustKindForDuration(preferences.contactsInviteTrustDefault),
        messageTrust: trustKindForDuration(preferences.contactsMessageTrustDefault),
      });
      sendFailure = null;
      onSent?.();
      onClose();
    } catch (cause: unknown) {
      sendFailure = { code: sentCode, error: normalizeContactsError(cause).code };
    } finally {
      sending = false;
    }
  }

  function startScan(): void {
    if (!canScan) return;
    scanFailed = false;
    scanning = true;
  }

  function acceptScan(text: string): void {
    code = text;
    scanning = false;
  }

  function failScan(): void {
    scanning = false;
    scanFailed = true;
  }
</script>

{#snippet mailboxAction()}
  <button type="button" class="notice-action-text" onclick={setUpMailbox}>{t("collaboration.share.setUpInvitations")}</button>
{/snippet}

<ContactsDialog
  title={t("contacts.addContact.title")}
  description={t("contacts.addContact.description")}
  {layer}
  initialFocus={codeInput}
  cancelLabel={t("contacts.invite.cancel")}
  confirmLabel={t("contacts.addContact.confirm")}
  confirmDisabled={!canSend}
  onConfirm={() => { void send(); }}
  {onClose}
>
  <label class="grid gap-1.5">
    <span class="contacts-field-label">{t("contacts.addContact.codeLabel")}</span>
    <textarea
      bind:this={codeInput}
      bind:value={code}
      class="field min-h-16 resize-none font-mono text-[0.8rem]"
      placeholder={t("contacts.addContact.codePlaceholder")}
      autocapitalize="off"
      autocomplete="off"
      spellcheck="false"
      rows="3"
    ></textarea>
  </label>

  {#if scanning}
    <div class="grid gap-2">
      <MobilePairingScanner decode={decodeContactCardQr} label={t("contacts.addContact.scan")} onInvitation={acceptScan} onError={failScan} />
      <p class="text-panel-detail text-center text-muted-foreground">{t("contacts.addContact.scanning")}</p>
      <button type="button" class="menu-item" onclick={() => { scanning = false; }}>
        <X size={16} class="text-muted-foreground" />
        <span>{t("contacts.addContact.stopScan")}</span>
      </button>
    </div>
  {:else}
    <button type="button" class={cn("menu-item", !canScan && "control-unavailable")} aria-disabled={!canScan || undefined} onclick={startScan}>
      <ScanLine size={16} class="text-muted-foreground" />
      <span>{t("contacts.addContact.scan")}</span>
    </button>
  {/if}

  {#if parsed}
    <div class="grid gap-2 rounded-floating-item border border-border px-3 py-2.5">
      <div class="flex min-w-0 items-center gap-2.5">
        <PersonAvatar displayName={parsed.displayName} color={parsed.color} size={30} />
        <PersonNameLines person={parsed} nameClass="text-sm font-medium text-foreground" />
      </div>
      <span class="contacts-field-label">{t("contacts.addContact.verificationLabel")}</span>
      <p class="font-mono text-[1.1rem] font-semibold tracking-[0.2em] wrap-break-word text-foreground tabular-nums" aria-live="polite">{parsed.verificationCode}</p>
      <p class="text-panel-detail text-muted-foreground">{t("contacts.addContact.verificationDescription")}</p>
    </div>
  {/if}

  {#if message}
    {#if sendError || parseError || scanFailed}
      <Notice
        class="text-panel-detail"
        {message}
        onRetry={sendError && canResend(sendError) ? resend : undefined}
        retryLabel={t("common.retry")}
        actions={sendError === "own_mailbox_missing" ? mailboxAction : undefined}
      />
    {:else}
      <p class="text-panel-detail text-muted-foreground" aria-live="polite">{message}</p>
    {/if}
  {/if}
</ContactsDialog>

<style>
  .contacts-field-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
</style>
