<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";

  /**
   * Warning about the Calendar assignment that chose the current Music, shown while it is unavailable or has an issue,
   * with its retry, play, review, and inspect actions.
   */
  let { onOpenIssues, class: className = "" }: {
    onOpenIssues: () => void;
    class?: string;
  } = $props();

  const player = getMusicPlayer();
  const { t } = getLocalization();
  const visibleContext = $derived(player.contextPlayback?.state === "overridden" ? null : player.contextPlayback);
  const contextSummary = $derived(visibleContext
    ? t("music.assignment.context.selectedBy", t(`music.assignment.phase.${visibleContext.phase}`), visibleContext.eventTitle)
    : "");
</script>

{#if visibleContext && (visibleContext.state === "unavailable" || visibleContext.issue)}
  <Notice
    class={className}
    tone="warning"
    title={contextSummary}
    message={visibleContext.issue
      ? `${t(`music.assignment.context.state.${visibleContext.state}`)} ${t(`music.assignment.context.issue.${visibleContext.issue}`)}`
      : t(`music.assignment.context.state.${visibleContext.state}`)}
    retryLabel={t("music.assignment.context.retry")}
    onRetry={visibleContext.state === "unavailable" ? () => player.requestContextRetry() : undefined}
    copy={false}
  >
    {#snippet actions()}
      {#if visibleContext.state === "prepared"}
        <button type="button" class="notice-action-text" onclick={() => { void player.playPlayback(); }}>{t("music.assignment.context.preparedPlay")}</button>
      {/if}
      {#if visibleContext.state === "unavailable"}
        <button type="button" class="notice-action-text" onclick={onOpenIssues}>{t("music.assignment.context.openIssues")}</button>
      {/if}
      <button type="button" class="notice-action-text" onclick={() => player.inspectContextAssignment()}>{t("music.assignment.context.inspect")}</button>
    {/snippet}
  </Notice>
{/if}
