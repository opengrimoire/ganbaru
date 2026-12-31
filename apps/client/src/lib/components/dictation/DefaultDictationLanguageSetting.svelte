<!-- @component The language that every dictation starts in, among the ones the user enabled. -->
<script lang="ts">
  import Select from "$lib/components/ui/Select.svelte";
  import { isDefaultDictationLanguage } from "$lib/dictation/default-language";
  import { dictationLanguageName } from "$lib/dictation/languages";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictationLanguages } from "$lib/stores/dictation-languages.svelte";

  const { t } = getLocalization();
  const languages = getDictationLanguages();

  const options = $derived([
    { value: "display", label: t("dictation.defaultLanguage.display") },
    { value: "automatic", label: t("dictation.automaticLanguage"), summary: t("dictation.defaultLanguage.automaticSummary") },
    ...languages.enabled.map((language) => {
      const { label, nativeLabel } = dictationLanguageName(language);
      return { value: language, label, summary: nativeLabel };
    }),
  ]);
</script>

<Select
  label={t("dictation.language")}
  description={t("dictation.defaultLanguage.description")}
  value={languages.defaultLanguage}
  {options}
  alignOptionSummaryEnd
  showSelectedSummary={false}
  onChange={(value) => { if (isDefaultDictationLanguage(value)) languages.setDefaultLanguage(value); }}
  canReset={languages.defaultLanguage !== "display"}
  onReset={() => languages.setDefaultLanguage("display")}
/>
