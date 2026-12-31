<!-- @component The running dictation: the waves of the voice, the language, and a stop button. The text keeps the focus. -->
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Mic from "@lucide/svelte/icons/mic";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import Square from "@lucide/svelte/icons/square";
  import Select from "$lib/components/ui/Select.svelte";
  import { dictationLanguageName, isDictationLanguage } from "$lib/dictation/languages";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictation } from "$lib/stores/dictation.svelte";
  import { getDictationLanguages } from "$lib/stores/dictation-languages.svelte";
  import VoiceWave from "./VoiceWave.svelte";

  const { t } = getLocalization();
  const dictation = getDictation();
  const languages = getDictationLanguages();
  /** The option that lets dictation find the language. */
  const AUTOMATIC = "automatic";
  const languageOptions = $derived([
    { value: AUTOMATIC, label: t("dictation.automaticLanguage"), help: t("dictation.automaticLanguageHelp") },
    ...languages.usable.map((language) => ({ value: language, label: dictationLanguageName(language).nativeLabel })),
  ]);

  const silent = $derived(dictation.phase.kind === "listening" && dictation.phase.silent);

  /** Keeps the focus and the caret in the text. */
  function keepFocus(event: MouseEvent): void {
    event.preventDefault();
  }

  function chooseLanguage(value: string): void {
    if (value === AUTOMATIC) void dictation.chooseLanguage(null);
    else if (isDictationLanguage(value)) void dictation.chooseLanguage(value);
  }
</script>

<div
  class="relative flex h-7 shrink-0 items-center rounded-full bg-primary/12 px-0.5 text-primary [--control-height:1.5rem] pointer-coarse:h-11 pointer-coarse:px-1 pointer-coarse:[--control-height:2.25rem]"
  role="group"
  aria-label={t("dictation.listening")}
  data-dictation-control
>
  <VoiceWave level={dictation.level} />
  <span class="relative grid size-6 place-items-center pointer-coarse:size-9 [&_svg]:size-3 pointer-coarse:[&_svg]:size-4" aria-hidden={!silent}>
    {#if dictation.phase.kind !== "listening"}
      <LoaderCircle strokeWidth={2} class="animate-spin motion-reduce:animate-none" aria-hidden="true" />
    {:else if silent}
      <span role="img" aria-label={t("dictation.noSound")} data-app-tooltip={t("dictation.noSound")}>
        <MicOff strokeWidth={2} aria-hidden="true" />
      </span>
    {:else}
      <Mic strokeWidth={2} aria-hidden="true" />
    {/if}
  </span>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="relative flex" onmousedown={keepFocus}>
    <Select
      inline
      appearance="quiet"
      class="w-auto [&>button]:gap-0.5 [&>button>svg]:-mr-0.75 [&>button]:rounded-full [&>button]:hover:bg-primary/15 [&>button]:focus-visible:bg-primary/15 [&>button]:active:bg-primary/20 [&>button]:aria-expanded:bg-primary/15"
      value={dictation.language ?? AUTOMATIC}
      options={languageOptions}
      triggerLabel={dictation.language?.split("-", 1)[0]?.toUpperCase() ?? t("dictation.automaticLanguageShort")}
      ariaLabel={t("dictation.language")}
      onChange={chooseLanguage}
    />
  </span>
  <button
    type="button"
    class="relative grid size-6 place-items-center rounded-full transition-colors hover:bg-primary/15 focus-visible:bg-primary/15 active:bg-primary/20 disabled:opacity-45 pointer-coarse:size-9"
    aria-label={t("dictation.stop")}
    data-app-tooltip={t("dictation.stop")}
    disabled={dictation.phase.kind === "finishing"}
    onmousedown={keepFocus}
    onclick={() => void dictation.finish()}
  >
    <Square strokeWidth={2} class="size-2.5 fill-current pointer-coarse:size-3.5" aria-hidden="true" />
  </button>
</div>
