<!--
  @component
  A link inside Settings > About text. It keeps the size of the text around it and opens in the system browser.
-->
<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";

  let { url, label }: { url: string; label: string } = $props();

  async function open(): Promise<void> {
    try {
      await openUrl(url);
    } catch (error: unknown) {
      console.warn("Failed to open external URL:", error);
    }
  }
</script>

<button
  type="button"
  class="inline max-w-full text-left wrap-anywhere underline decoration-muted-foreground/50 underline-offset-2 transition-colors hover:text-foreground focus:outline-none focus-visible:ring-1 focus-visible:ring-ring"
  onclick={() => void open()}
>{label}</button>
