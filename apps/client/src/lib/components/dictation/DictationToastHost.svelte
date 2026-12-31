<!-- @component Says why a dictation stopped by itself or did not start, and offers another try. -->
<script lang="ts">
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import type { DictationFailure } from "$lib/dictation/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDictation } from "$lib/stores/dictation.svelte";

  const TOAST_TIMEOUT_MS = 6_000;
  const { t } = getLocalization();
  const dictation = getDictation();

  function message(failure: DictationFailure): string {
    switch (failure) {
      case "unavailable": return t("dictation.failure.unavailable");
      case "denied": return t("dictation.failure.denied");
      case "no_text": return t("dictation.failure.noText");
      case "no_microphone": return t("dictation.failure.noMicrophone");
      case "microphone_lost": return t("dictation.failure.microphoneLost");
      case "recording_unavailable": return t("dictation.failure.recordingUnavailable");
      case "failed": return t("dictation.failure.failed");
    }
  }

  /** Whether another try can work without a step of the user first. */
  function canRetry(failure: DictationFailure): boolean {
    return failure !== "unavailable" && failure !== "no_text";
  }

  function retry(): void {
    if (dictation.phase.kind === "failed") void dictation.toggle(dictation.phase.place);
  }

  $effect(() => {
    if (dictation.phase.kind !== "failed") return;
    const timer = setTimeout(() => dictation.dismiss(), TOAST_TIMEOUT_MS);
    return () => clearTimeout(timer);
  });
</script>

{#if dictation.failure !== null}
  <ActionToast
    message={message(dictation.failure)}
    variant="error"
    wrap
    actionLabel={canRetry(dictation.failure) ? t("common.retry") : undefined}
    onAction={retry}
    onDismiss={() => dictation.dismiss()}
  />
{/if}
