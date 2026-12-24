<script lang="ts">
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import type { ProviderFileRead } from "$lib/chat/contracts";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Select from "$lib/components/ui/Select.svelte";

  /**
   * Text editor for one group of provider files. Edits stay drafts that the dialog's footer saves,
   * and each file shows its saved contents until the user types in it, so switching files keeps
   * every draft.
   */
  let {
    files,
    label,
    docsLabel,
    placeholder,
    drafts,
    disabled,
    onOpenDocs,
    onDraft,
  }: {
    files: ProviderFileRead[];
    label: string;
    /** Accessible name of the button that opens the documentation. */
    docsLabel: string;
    placeholder: string;
    /** Edited text, keyed by file ID. */
    drafts: Readonly<Record<string, string>>;
    disabled: boolean;
    /** Opens the provider's documentation of these files; without one the button is left out. */
    onOpenDocs?: () => void;
    onDraft: (fileId: string, contents: string) => void;
  } = $props();

  const { t } = getLocalization();
  let selectedFileId = $state<string | null>(null);

  const selectedFile = $derived(files.find((file) => file.fileId === selectedFileId) ?? files[0] ?? null);
  const contents = $derived(selectedFile ? drafts[selectedFile.fileId] ?? selectedFile.contents : "");
  const fileOptions = $derived(files.map((file) => ({
    value: file.fileId,
    label: file.name,
    summary: file.format.toUpperCase(),
  })));
</script>

{#if selectedFile}
  <div class="flex shrink-0 flex-col gap-2">
    <div class="flex items-center justify-between gap-3 px-1">
      <div class="min-w-0 flex-1">
        <div class="truncate text-[0.866667rem] text-foreground">{label}</div>
        {#if files.length > 1}
          <Select inline class="w-full" value={selectedFile.fileId} options={fileOptions} onChange={(fileId) => { selectedFileId = fileId; }} ariaLabel={`${label}: ${t("settings.agents.files.fileLabel")}`} />
        {/if}
        <div class="wrap-break-word text-[0.8rem] leading-5 text-muted-foreground">{selectedFile.path}</div>
      </div>
      {#if onOpenDocs}
        <button type="button" class={SETTINGS_SECONDARY_BUTTON_CLASS} aria-label={docsLabel} onclick={onOpenDocs}>
          <ExternalLink size={14} />
          {t("settings.agents.files.docs.open")}
        </button>
      {/if}
    </div>
    <textarea
      class="h-[min(16rem,30vh)] min-h-28 w-full resize-y rounded-floating-item border border-border bg-transparent p-3 font-mono text-[0.766667rem] leading-5 text-foreground outline-none placeholder:text-muted-foreground"
      value={contents}
      aria-label={`${label}: ${selectedFile.name}`}
      {placeholder}
      {disabled}
      spellcheck="false"
      autocapitalize="off"
      oninput={(event) => onDraft(selectedFile.fileId, event.currentTarget.value)}
    ></textarea>
  </div>
{/if}
