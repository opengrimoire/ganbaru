<script lang="ts">
  import OnboardingReplayView from "./OnboardingReplayView.svelte";
  import OnboardingWindowFrame from "./OnboardingWindowFrame.svelte";

  /**
   * Temporary desktop entry to replay the onboarding tour during development: the replay inside the onboarding window
   * frame, whose close button calls `onClose` like the last screen's Continue and Escape.
   */
  let { onClose }: { onClose: () => void } = $props();
</script>

<OnboardingReplayView {onClose}>
  {#snippet frame(content)}
    <OnboardingWindowFrame class="app-shell" {onClose}>
      {@render content()}
    </OnboardingWindowFrame>
  {/snippet}
</OnboardingReplayView>
