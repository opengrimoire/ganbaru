<!--
  @component
  Opens a dialog or panel that loads on its first use, for surfaces few people open. Render it while the surface is
  open. A load that fails shows its notice with a retry where the surface would be.
-->
<script lang="ts" generics="Props extends Record<string, unknown>">
  import { onMount, type Component } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { LazyComponentImporter } from "$lib/lazy-component-loader";

  type DialogState =
    | { phase: "loading" }
    | { phase: "failed" }
    | { phase: "ready"; Dialog: Component<Props> };

  let {
    load,
    dialogProps,
    label,
    onClose,
  }: {
    load: LazyComponentImporter<Component<Props>>;
    dialogProps: Props;
    /** Name of the dialog, for the notice of a failed load. */
    label: string;
    /** Closes the surface when the person dismisses the notice. */
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  let dialog = $state.raw<DialogState>({ phase: "loading" });

  async function loadDialog(): Promise<void> {
    try {
      const module = await load();
      dialog = { phase: "ready", Dialog: module.default };
    } catch (error: unknown) {
      console.error(`load the dialog "${label}" failed`, error);
      dialog = { phase: "failed" };
    }
  }

  onMount(() => void loadDialog());
</script>

{#if dialog.phase === "ready"}
  <dialog.Dialog {...dialogProps} />
{:else if dialog.phase === "failed"}
  <Notice layout="floating" message={t("common.viewLoadFailed", label)} onRetry={loadDialog} copy={false} onDismiss={onClose} />
{/if}
