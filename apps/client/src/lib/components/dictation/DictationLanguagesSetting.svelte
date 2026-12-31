<!--
  @component
  The languages the user dictates in, several at once. The included ones stay on, and the others say how far the
  download of their speech model is.
-->
<script lang="ts">
  import ProgressBar from "$lib/components/ui/ProgressBar.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import {
    DICTATION_LANGUAGES,
    dictationLanguageName,
    isDictationLanguage,
    isIncludedDictationLanguage,
    type DictationLanguage,
  } from "$lib/dictation/languages";
  import { formatByteSize } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictationLanguages } from "$lib/stores/dictation-languages.svelte";

  const localization = getLocalization();
  const { t } = localization;
  const languages = getDictationLanguages();

  const offered = [...DICTATION_LANGUAGES].sort((left, right) =>
    Number(isIncludedDictationLanguage(right)) - Number(isIncludedDictationLanguage(left))
    || dictationLanguageName(left).label.localeCompare(dictationLanguageName(right).label, "en"));

  /** The name in the language itself, with the size of a download that is still to come. */
  function summary(language: DictationLanguage): string {
    const { nativeLabel } = dictationLanguageName(language);
    const model = languages.modelOf(language);
    if (model === null || model.downloadBytes === null || model.state?.kind === "installed") return nativeLabel;
    return `${nativeLabel} · ${formatByteSize(localization.locale, model.downloadBytes)}`;
  }

  const options = $derived(offered.map((language) => ({
    value: language,
    label: dictationLanguageName(language).label,
    summary: summary(language),
    unavailableReason: isIncludedDictationLanguage(language) ? t("dictation.languages.included") : undefined,
  })));

  /** The enabled languages of each model that is not on this device yet, one entry per model. */
  const missing = $derived.by(() => {
    const found = new Map<string, { names: string[]; failed: boolean; percent: number | null }>();
    for (const language of languages.enabled) {
      const model = languages.modelOf(language);
      const state = model?.state;
      if (!model || !state || state.kind === "installed") continue;
      const key = model.languages.join(" ");
      const entry = found.get(key) ?? {
        names: [],
        failed: state.kind === "failed",
        percent: state.kind === "downloading" ? state.percent : null,
      };
      entry.names.push(dictationLanguageName(language).nativeLabel);
      found.set(key, entry);
    }
    return [...found].map(([key, entry]) => ({ key, ...entry, name: entry.names.join(", ") }));
  });
</script>

<Select
  label={t("dictation.languages.label")}
  description={t("dictation.languages.description")}
  value=""
  selected={new Set<string>(languages.enabled)}
  {options}
  triggerLabel={t("dictation.languages.count", languages.enabled.length)}
  searchPlaceholder={t("dictation.languages.search")}
  emptyLabel={t("dictation.languages.none")}
  alignOptionSummaryEnd
  onOpen={() => void languages.follow()}
  onChange={(value) => { if (isDictationLanguage(value)) languages.toggle(value); }}
  canReset={!languages.isDefault}
  onReset={() => languages.reset()}
/>
{#each missing as model (model.key)}
  {#if model.failed}
    <div class="flex items-center justify-between gap-4 px-1 text-[0.8rem]" role="alert">
      <span class="min-w-0 flex-1 text-muted-foreground">{t("dictation.languages.failed", model.name)}</span>
      <button type="button" class="rounded-md px-2.5 py-1 text-foreground transition-colors hover:bg-accent" onclick={() => void languages.download()}>
        {t("common.retry")}
      </button>
    </div>
  {:else}
    <div class="flex flex-col gap-1.5 px-1 text-[0.8rem] text-muted-foreground">
      <span>{t("dictation.languages.downloading", model.name)}</span>
      <ProgressBar value={model.percent === null ? null : model.percent / 100} label={t("dictation.languages.downloading", model.name)} />
    </div>
  {/if}
{/each}
