<!--
  @component
  The license texts of all the software that ships with the app. They load when this opens, because they are long and
  few people read them.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { parseThirdPartyNotices, type ThirdPartyNotice } from "$lib/vault/third-party-notices";

  type NoticesState =
    | { phase: "loading" }
    | { phase: "failed" }
    | { phase: "ready"; notices: ThirdPartyNotice[] };

  const { t } = getLocalization();
  let content = $state.raw<NoticesState>({ phase: "loading" });

  async function loadNotices(): Promise<void> {
    try {
      const files = await Promise.all([
        import("../../../../../../third-party-notices/other.txt?raw"),
        import("../../../../../../third-party-notices/rust.txt?raw"),
        import("../../../../../../third-party-notices/npm.txt?raw"),
      ]);
      content = { phase: "ready", notices: files.flatMap((file) => parseThirdPartyNotices(file.default)) };
    } catch (error: unknown) {
      console.error("load the third-party licenses failed", error);
      content = { phase: "failed" };
    }
  }

  onMount(() => void loadNotices());
</script>

{#if content.phase === "ready"}
  {#each content.notices as notice, index (index)}
    <!-- Only the notices near the scroll position are laid out, so the long list opens at once. -->
    <section
      class="flex flex-col gap-3 px-1 pb-6 text-sm leading-6 [contain-intrinsic-size:auto_30rem] [content-visibility:auto]"
      lang="en"
      dir="ltr"
      data-selectable-content
    >
      <h3 class="text-foreground">{notice.names}</h3>
      {#each notice.paragraphs as paragraph, paragraphIndex (paragraphIndex)}
        <p class="whitespace-pre-line text-muted-foreground">{paragraph}</p>
      {/each}
    </section>
  {/each}
{:else if content.phase === "failed"}
  <Notice message={t("common.viewLoadFailed", t("settings.about.thirdPartyLicenses"))} onRetry={loadNotices} copy={false} />
{/if}
