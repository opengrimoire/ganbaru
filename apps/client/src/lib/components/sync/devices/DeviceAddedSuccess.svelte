<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import { fade, scale } from "svelte/transition";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { prefersReducedMotion } from "$lib/utils/smooth-swap";

  /**
   * Confirms in onboarding that `device` now syncs with this one, in place of the add device instructions. With
   * `align` set to start it lines up on the left, where the desktop welcome screens put their titles.
   */
  let { device, align = "center" }: { device: string; align?: "center" | "start" } = $props();

  const { t } = getLocalization();
  const duration = prefersReducedMotion() ? 0 : 220;
</script>

<div class={align === "start" ? "flex flex-col items-start gap-3" : "flex flex-col items-center gap-3 text-center"} role="status" in:fade|global={{ duration }}>
  <div in:scale|global={{ duration, start: 0.6 }}>
    <CircleCheck size={48} strokeWidth={1.6} class="text-primary" aria-hidden="true" />
  </div>
  <h1
    class={align === "start"
      ? "text-2xl leading-tight font-semibold tracking-tight text-foreground @min-[560px]:text-3xl @min-[860px]:text-4xl"
      : "text-2xl font-semibold leading-tight text-foreground min-[560px]:text-3xl"}
    dir="auto"
  >
    {t("syncDevices.addedTitle", device)}
  </h1>
  <p class="text-sm leading-6 text-muted-foreground">{t("syncDevices.addedDescription")}</p>
</div>
