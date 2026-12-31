<!-- @component The running dictation: the loudness of the voice, the language, and a stop button. The text keeps the focus. -->
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import Square from "@lucide/svelte/icons/square";
  import Select from "$lib/components/ui/Select.svelte";
  import { DICTATION_LANGUAGES, DICTATION_LANGUAGE_NAMES, isDictationLanguage } from "$lib/dictation/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictation } from "$lib/stores/dictation.svelte";

  /** How much each bar answers to the voice. */
  const BAR_WEIGHTS = [0.6, 1, 0.8, 0.5] as const;
  const BAR_REST = 0.18;

  const { t } = getLocalization();
  const dictation = getDictation();
  const languageOptions = DICTATION_LANGUAGES.map((language) => ({ value: language, label: DICTATION_LANGUAGE_NAMES[language] }));

  const silent = $derived(dictation.phase.kind === "listening" && dictation.phase.silent);

  /** Keeps the focus and the caret in the text. */
  function keepFocus(event: MouseEvent): void {
    event.preventDefault();
  }
</script>

<div
  class="flex h-7 shrink-0 items-center rounded-full bg-primary/12 pl-2 pr-0.5 text-primary [--control-height:1.5rem] pointer-coarse:h-11 pointer-coarse:pl-3 pointer-coarse:pr-1 pointer-coarse:[--control-height:2.25rem]"
  role="group"
  aria-label={t("dictation.listening")}
  data-dictation-control
>
  <span class="grid h-4 w-5 place-items-center" aria-hidden={!silent}>
    {#if dictation.phase.kind !== "listening"}
      <LoaderCircle size={14} strokeWidth={2} class="animate-spin motion-reduce:animate-none" aria-hidden="true" />
    {:else if silent}
      <span role="img" aria-label={t("dictation.noSound")} data-app-tooltip={t("dictation.noSound")}>
        <MicOff size={14} strokeWidth={2} aria-hidden="true" />
      </span>
    {:else}
      <span class="flex h-4 items-center gap-0.5">
        {#each BAR_WEIGHTS as weight, index (index)}
          <span
            class="h-full w-0.5 rounded-full bg-current transition-transform duration-100 ease-linear motion-reduce:transition-none"
            style:transform={`scaleY(${Math.max(BAR_REST, Math.min(1, dictation.level * weight))})`}
          ></span>
        {/each}
      </span>
    {/if}
  </span>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="flex" onmousedown={keepFocus}>
    <Select
      inline
      appearance="quiet"
      class="w-auto"
      value={dictation.language}
      options={languageOptions}
      triggerLabel={dictation.language.toUpperCase()}
      ariaLabel={t("dictation.language")}
      onChange={(value) => { if (isDictationLanguage(value)) void dictation.chooseLanguage(value); }}
    />
  </span>
  <button
    type="button"
    class="grid size-6 place-items-center rounded-full transition-colors hover:bg-primary/15 focus-visible:bg-primary/15 disabled:opacity-45 pointer-coarse:size-9"
    aria-label={t("dictation.stop")}
    data-app-tooltip={t("dictation.stop")}
    disabled={dictation.phase.kind === "finishing"}
    onmousedown={keepFocus}
    onclick={() => void dictation.finish()}
  >
    <Square size={11} strokeWidth={2} class="fill-current" aria-hidden="true" />
  </button>
</div>
