<script lang="ts">
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import type { ProviderFileRead } from "$lib/chat/contracts";
  import { getLocalization } from "$lib/i18n/translator.svelte";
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
    /** Name of the documentation the button beside the label opens. */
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
    <div class="px-1">
      <div class="flex items-center gap-1">
        <span class="min-w-0 truncate text-[0.866667rem] text-foreground">{label}</span>
        {#if onOpenDocs}
          <button type="button" class="docs-button" aria-label={docsLabel} data-app-tooltip={docsLabel} onclick={onOpenDocs}>
            <ExternalLink size={13} />
          </button>
        {/if}
      </div>
      {#if files.length > 1}
        <Select inline class="w-full" value={selectedFile.fileId} options={fileOptions} onChange={(fileId) => { selectedFileId = fileId; }} ariaLabel={`${label}: ${t("settings.agents.files.fileLabel")}`} />
      {/if}
      <div class="wrap-break-word text-[0.8rem] leading-5 text-muted-foreground">{selectedFile.path}</div>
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

<style>
  .docs-button { display:grid; width:1.5rem; height:1.5rem; flex:0 0 auto; place-items:center; border-radius:0.375rem; color:var(--muted-foreground); }
  .docs-button:hover { background:var(--accent); color:var(--foreground); }
  @media (pointer: coarse) { .docs-button { width:2.5rem; height:2.5rem; } }
</style>
