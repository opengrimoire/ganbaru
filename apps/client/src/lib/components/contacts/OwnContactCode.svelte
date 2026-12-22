<script lang="ts">
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import { ownCodeProblem } from "$lib/contacts/presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getContacts } from "$lib/stores/contacts.svelte";

  /** The person's own contact code to copy, with the verification code the other person compares. */
  const { t } = getLocalization();
  const contacts = getContacts();
  const fieldId = $props.id();
  const card = $derived(contacts.card);
  const problem = $derived(ownCodeProblem(t, contacts));
</script>

<div class="grid min-w-0 gap-1.5">
  <label class="text-panel-detail text-muted-foreground" for={fieldId}>{t("contacts.addContact.yourCode")}</label>
  <div class="flex min-w-0 items-center gap-1">
    <input id={fieldId} class="field min-w-0 flex-1 truncate font-mono text-[0.8rem]" type="text" readonly value={card?.text ?? ""} aria-busy={contacts.cardLoading} />
    <CopyButton text={card?.text ?? ""} disabled={card === null} label={t("contacts.card.copyCode")} copiedLabel={t("contacts.card.copied")} failedLabel={t("contacts.card.copyFailed")} />
  </div>
  <p class="min-h-lh text-panel-detail wrap-break-word text-muted-foreground" role="status">
    {#if problem !== null}{problem}{:else if card !== null}{t("contacts.card.verificationLabel")} <span class="font-mono font-semibold tracking-[0.2em] text-foreground tabular-nums">{card.verificationCode}</span>{/if}
  </p>
</div>
