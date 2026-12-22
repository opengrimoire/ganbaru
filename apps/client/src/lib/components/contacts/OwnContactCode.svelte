<script lang="ts">
  import QrCode from "@lucide/svelte/icons/qr-code";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import { describeCardError } from "$lib/contacts/presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import ContactQr from "./ContactQr.svelte";

  /**
   * The person's own contact code to hand over, with the verification code the other person compares. `titled` is for a
   * dialog that already names the code and exists to show it, so the label is only read aloud and the QR code starts open.
   */
  let { titled = false }: { titled?: boolean } = $props();
  const { t } = getLocalization();
  const contacts = getContacts();
  const preferences = getPreferences();
  const fieldId = $props.id();
  let qrToggled = $state(false);
  const qrShown = $derived(titled !== qrToggled);

  const card = $derived(contacts.card);
  /** Why the code is missing, or why nobody can use it yet. */
  const problem = $derived.by(() => {
    if (contacts.cardError) return describeCardError(t, contacts.cardError.code);
    if (contacts.identity && !contacts.identity.privateKeyAvailable) return t("contacts.card.keyPending");
    if (card && card.endpointHint === "" && !card.hasMailbox) return t("contacts.card.unreachable");
    return null;
  });
</script>

<div class="grid min-w-0 gap-1.5">
  <label class={titled ? "sr-only" : "text-panel-detail text-muted-foreground"} for={fieldId}>{t("contacts.addContact.yourCode")}</label>
  <div class="flex min-w-0 items-center gap-1">
    <input id={fieldId} class="field min-w-0 flex-1 truncate font-mono text-[0.8rem]" type="text" readonly value={card?.text ?? ""} aria-busy={contacts.cardLoading} />
    <CopyButton text={card?.text ?? ""} disabled={card === null} label={t("contacts.card.copyCode")} copiedLabel={t("contacts.card.copied")} failedLabel={t("contacts.card.copyFailed")} />
    <button
      type="button"
      class="qr-toggle"
      aria-pressed={qrShown}
      aria-label={qrShown ? t("contacts.addContact.hideQr") : t("contacts.addContact.showQr")}
      data-app-tooltip={qrShown ? t("contacts.addContact.hideQr") : t("contacts.addContact.showQr")}
      disabled={card === null}
      onclick={() => { qrToggled = !qrToggled; }}
    ><QrCode size={14} aria-hidden="true" /></button>
  </div>
  <p class="min-h-lh text-panel-detail wrap-break-word text-muted-foreground" role="status">
    {#if problem !== null}{problem}{:else if card !== null}{t("contacts.card.verificationLabel")} <span class="font-mono font-semibold tracking-[0.2em] text-foreground tabular-nums">{card.verificationCode}</span>{/if}
  </p>
  {#if qrShown && card !== null}
    <ContactQr matrix={card.qr} label={t("contacts.card.qrLabel", preferences.profileDisplayName || t("contacts.you"))} class="w-52 justify-self-center" />
  {/if}
</div>

<style>
  .qr-toggle { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--radius-floating-item); color: var(--muted-foreground); }
  .qr-toggle:hover:not(:disabled), .qr-toggle[aria-pressed="true"] { background: var(--accent); color: var(--foreground); }
  .qr-toggle:disabled { opacity: 0.4; }
  @media (pointer: coarse) { .qr-toggle { width: 2.5rem; height: 2.5rem; } }
</style>
