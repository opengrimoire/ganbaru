<!--
  @component
  Copies the text of quick notes. The icon turns into a check for a moment after the copy, which confirms it in place.
-->
<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** How long the check stays after a copy. */
  const COPIED_MS = 1_500;

  let {
    buttonClass,
    iconClass,
    disabled = false,
    onCopy,
  }: {
    buttonClass: string;
    iconClass: string;
    /** Whether the notes hold no text to copy. */
    disabled?: boolean;
    /** Copies the text and reports its own failure; gives whether the text was copied. */
    onCopy: () => Promise<boolean>;
  } = $props();

  const { t } = getLocalization();
  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;
  const label = $derived(copied ? t("quickNotes.editor.textCopied") : t("quickNotes.action.copyText"));

  async function copy(): Promise<void> {
    if (!await onCopy()) return;
    if (timer) clearTimeout(timer);
    copied = true;
    timer = setTimeout(() => { copied = false; }, COPIED_MS);
  }

  $effect(() => () => { if (timer) clearTimeout(timer); });
</script>

<button class={[buttonClass, "disabled:pointer-events-none disabled:opacity-40"]} type="button" {disabled} aria-label={label} title={label} onclick={() => void copy()}>
  {#if copied}<Check class={iconClass} strokeWidth={1.5} aria-hidden="true" />{:else}<Copy class={iconClass} strokeWidth={1.5} aria-hidden="true" />{/if}
</button>
<span class="sr-only" role="status">{copied ? t("quickNotes.editor.textCopied") : ""}</span>
