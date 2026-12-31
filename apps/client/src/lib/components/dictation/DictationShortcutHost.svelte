<!--
  @component
  Answers the system shortcut that starts and stops dictation. In a text of this window without a microphone button, the
  running dictation shows at the bottom. The host window also starts the dictations in other apps.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import {
    dictateAnywhere,
    onDictationShortcut,
    onDictationShortcutElsewhere,
    readDictationShortcut,
  } from "$lib/api/dictation-shortcut";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { readPreferredVoiceInput } from "$lib/quick-notes/voice-input-preference";
  import { getDictation } from "$lib/stores/dictation.svelte";
  import DictationPill from "./DictationPill.svelte";

  let { host }: {
    /** Whether this window answers for the dictations in other apps. */
    host: boolean;
  } = $props();

  /** The shortcut keeps the path of the app, which an update can change. It is checked once the start is over. */
  const SHORTCUT_CHECK_DELAY_MS = 10_000;

  const { t } = getLocalization();
  const dictation = getDictation();

  function dictateElsewhere(): void {
    dictateAnywhere(dictation.language, readPreferredVoiceInput(), {
      title: t("dictationShortcut.anywhere.title"),
      listening: t("dictationShortcut.anywhere.listening"),
      noSound: t("dictation.noSound"),
      noText: t("dictation.failure.noText"),
      secret: t("dictationShortcut.anywhere.secret"),
      unavailable: t("dictation.failure.unavailable"),
      noMicrophone: t("dictation.failure.noMicrophone"),
      microphoneLost: t("dictation.failure.microphoneLost"),
      failed: t("dictation.failure.failed"),
    }).catch((error: unknown) => console.warn("dictation in another app did not start", error));
  }

  function follow(listening: Promise<() => void>): () => void {
    listening.catch((error: unknown) => console.error("the dictation shortcut is not heard", error));
    return () => void listening.then((stop) => stop(), () => undefined);
  }

  onMount(() => {
    dictation.follow();
    const stop = follow(onDictationShortcut(() => void dictation.press()));
    if (!host) return stop;
    const stopElsewhere = follow(onDictationShortcutElsewhere(dictateElsewhere));
    const check = setTimeout(() => {
      readDictationShortcut().catch((error: unknown) => console.warn("the dictation shortcut was not checked", error));
    }, SHORTCUT_CHECK_DELAY_MS);
    return () => {
      clearTimeout(check);
      stopElsewhere();
      stop();
    };
  });
</script>

{#if dictation.runsAt(null)}
  <div class="fixed bottom-4 left-1/2 z-70 -translate-x-1/2 rounded-full border border-border bg-popover shadow-floating">
    <DictationPill />
  </div>
{/if}
