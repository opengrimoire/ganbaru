<script lang="ts">
  import ScanLine from "@lucide/svelte/icons/scan-line";
  import X from "@lucide/svelte/icons/x";
  import { onMount } from "svelte";
  import { isRetryableCollaborationError } from "$lib/api/collaboration";
  import { decodeContactCardQr, normalizeContactsError, parseContactCard, type ContactsErrorCode, type ParsedContactCard } from "$lib/api/contacts";
  import { isCodeTextTooLong, isInvitationCodeText } from "$lib/components/invitations/code-flows";
  import MobilePairingScanner from "$lib/components/sync/devices/MobilePairingScanner.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { describeContactSendError } from "$lib/contacts/presentation";
  import { trustKindForDuration } from "$lib/contacts/trust";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getInvitationCodes } from "$lib/stores/invitation-codes.svelte";
  import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import ContactsDialog from "./ContactsDialog.svelte";
  import OwnContactCode from "./OwnContactCode.svelte";
  import PersonAvatar from "./PersonAvatar.svelte";
  import PersonNameLines from "./PersonNameLines.svelte";

  /**
   * Connects two people: it shows this person's code to hand over, and takes the code they were handed. The field takes
   * a contact code or an invitation code, so nobody has to tell them apart. A contact code is parsed natively as soon as
   * it is typed, so the other person's name and verification code appear before the request leaves, and the request
   * carries the trust defaults from Settings. An invitation code is redeemed, and the dialog then shows the verification
   * code both people compare while the inviter approves.
   */
  let {
    layer = "first",
    onClose,
  }: {
    layer?: "first" | "second";
    onClose: () => void;
  } = $props();

  const PARSE_DEBOUNCE_MS = 250;
  const { t } = getLocalization();
  const contacts = getContacts();
  const preferences = getPreferences();
  const codes = getInvitationCodes();
  /** Redeeming an invitation code needs a computer. */
  const canRedeem = __GANBARU_BUILD_PLATFORM__ !== "android";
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
  const invitationCode = $derived(isInvitationCodeText(code));
  const redeem = $derived(codes.redeem);
  const redeemed = $derived(redeem.phase === "redeemed" ? redeem.result : null);
  const redeeming = $derived(redeem.phase === "redeeming");
  const redeemError = $derived(redeem.phase === "entering" && redeem.error !== null && invitationCode ? redeem.error.code : null);
  const redeemable = $derived(invitationCode && canRedeem && !redeeming && !isCodeTextTooLong(code));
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
    if (sendError) return describeContactSendError(t, sendError);
    if (parseError) return t("contacts.addContact.invalid");
    if (scanFailed) return t("contacts.addContact.scanFailed");
    return blocker;
  });
  const canSend = $derived(parsed !== null && blocker === null && !sending);

  $effect(() => {
    const text = invitationCode ? "" : trimmedCode;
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

  /** Redeems the pasted invitation code; the store keeps its failure until the text changes. */
  function redeemCode(): void {
    if (!redeemable) return;
    codes.openRedeem();
    codes.editRedeem(code);
    codes.submitRedeem();
  }

  function confirm(): void {
    if (redeemed !== null) onClose();
    else if (invitationCode) redeemCode();
    else void send();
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

  onMount(() => {
    void contacts.loadCard().catch(() => undefined);
    return () => codes.closeRedeem();
  });
</script>

{#snippet mailboxAction()}
  <button type="button" class="notice-action-text" onclick={() => getInvitationServer().openDialog()}>{t("contacts.server.setUp")}</button>
{/snippet}

<ContactsDialog
  title={redeemed === null ? t("contacts.addContact.title") : t("collaboration.inbox.redeem.redeemedTitle")}
  description={redeemed === null ? null : t("collaboration.inbox.redeem.redeemedDescription", redeemed.inviterName ?? t("collaboration.inbox.redeem.unknownInviter"))}
  {layer}
  initialFocus={codeInput}
  cancelLabel={redeemed === null ? t("contacts.invite.cancel") : null}
  confirmLabel={redeemed !== null ? t("collaboration.inbox.redeem.done") : invitationCode ? t("collaboration.inbox.redeem.submit") : t("contacts.addContact.confirm")}
  confirmDisabled={redeemed === null && (invitationCode ? !redeemable : !canSend)}
  onConfirm={confirm}
  {onClose}
>
{#if redeemed !== null}
  <div class="grid gap-1">
    <span class="contacts-field-label">{t("collaboration.inbox.redeem.verification")}</span>
    <output class="field py-0 font-mono text-lg tracking-widest select-all">{redeemed.verificationCode}</output>
    <p class="text-panel-detail text-muted-foreground">{t("collaboration.inbox.redeem.verificationHint")}</p>
  </div>
{:else}
  <OwnContactCode />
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
      readonly={redeeming}
      oninput={() => { if (redeemError !== null) codes.editRedeem(code); }}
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
  {:else if canScan}
    <button type="button" class="menu-item" onclick={startScan}>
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

  {#if invitationCode}
    {#if !canRedeem}
      <p class="text-panel-detail text-muted-foreground" aria-live="polite">{t("contacts.addContact.invitationOnComputer")}</p>
    {:else if redeeming}
      <Loading layout="inline" delay={0} label={t("collaboration.inbox.redeem.submit")} />
    {:else if isCodeTextTooLong(code)}
      <Notice class="text-panel-detail" message={t("collaboration.inbox.redeem.tooLong")} copy={false} />
    {:else if redeemError !== null}
      <Notice
        class="text-panel-detail"
        message={t(`collaboration.share.error.${redeemError}`)}
        onRetry={isRetryableCollaborationError(redeemError) ? redeemCode : undefined}
        retryLabel={t("collaboration.inbox.retry")}
        actions={redeemError === "no_mailbox" ? mailboxAction : undefined}
        copy={false}
      />
    {/if}
  {:else if message}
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
{/if}
</ContactsDialog>

<style>
  .contacts-field-label { color: var(--muted-foreground); font-size: var(--panel-detail-font-size); font-weight: 500; line-height: 1.4; }
</style>
