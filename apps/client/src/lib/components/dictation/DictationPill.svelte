<!-- @component The running dictation: the language and a stop button over the waves of the voice. The text keeps the focus. -->
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import Square from "@lucide/svelte/icons/square";
  import Select from "$lib/components/ui/Select.svelte";
  import { dictationLanguageName, isDictationLanguage } from "$lib/dictation/languages";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictation } from "$lib/stores/dictation.svelte";
  import { getDictationLanguages } from "$lib/stores/dictation-languages.svelte";
  import { cn } from "$lib/utils";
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
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="relative flex" data-app-tooltip={silent ? t("dictation.noSound") : undefined} onmousedown={keepFocus}>
    <Select
      inline
      appearance="quiet"
      class={cn(
        "w-auto [&>button]:gap-0.5 [&>button]:rounded-full [&>button]:pl-2 [&>button]:hover:bg-primary/15 [&>button]:focus-visible:bg-primary/15 [&>button]:active:bg-primary/20 [&>button]:aria-expanded:bg-primary/15 pointer-coarse:[&>button]:pr-2.5 pointer-coarse:[&>button]:pl-3 [&>button>svg]:-mr-0.75",
        silent && "[&>button>svg]:invisible",
      )}
      value={dictation.language ?? AUTOMATIC}
      options={languageOptions}
      triggerLabel={dictation.language?.split("-", 1)[0]?.toUpperCase() ?? t("dictation.automaticLanguageShort")}
      ariaLabel={t("dictation.language")}
      onChange={chooseLanguage}
    />
    {#if silent}
      <!-- It takes the place of the arrow, so a pause in the speech does not move the control. -->
      <span class="pointer-events-none absolute inset-y-0 right-0.5 grid place-items-center pointer-coarse:right-1.5" role="img" aria-label={t("dictation.noSound")}>
        <MicOff size={11} strokeWidth={2} aria-hidden="true" />
      </span>
    {/if}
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
    {#if dictation.phase.kind === "listening"}
      <Square strokeWidth={2} class="size-2.5 fill-current pointer-coarse:size-3.5" aria-hidden="true" />
    {:else}
      <LoaderCircle strokeWidth={2} class="size-3 animate-spin motion-reduce:animate-none pointer-coarse:size-4" aria-hidden="true" />
    {/if}
  </button>
</div>
