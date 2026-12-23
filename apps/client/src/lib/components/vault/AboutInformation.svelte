<!--
  @component
  Opens the license or credits dialog and loads it on demand, because few people open it and its texts are long.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { AboutInformationKind } from "$lib/vault/about-information";
  import type { ShippedSoftware, SoftwareSource } from "$lib/vault/third-party-notices";

  type DialogState =
    | { phase: "loading" }
    | { phase: "failed" }
    | { phase: "ready"; Dialog: typeof import("./AboutInformationDialog.svelte").default; shipped: readonly ShippedSoftware[] };

  let { kind, onClose }: { kind: AboutInformationKind; onClose: () => void } = $props();

  const { t } = getLocalization();
  let dialog = $state.raw<DialogState>({ phase: "loading" });

  /** Loads the software that the dialog lists, with its license texts. The other kinds list none. */
  async function loadSoftware(source: SoftwareSource): Promise<readonly ShippedSoftware[]> {
    const { loadShippedSoftware } = await import("$lib/vault/third-party-notices");
    return loadShippedSoftware(source);
  }

  async function loadDialog(): Promise<void> {
    try {
      const [module, shipped] = await Promise.all([
        import("./AboutInformationDialog.svelte"),
        kind === "rust" || kind === "npm" || kind === "other" ? loadSoftware(kind) : [],
      ]);
      dialog = { phase: "ready", Dialog: module.default, shipped };
    } catch (error: unknown) {
      console.error("load the about information dialog failed", error);
      dialog = { phase: "failed" };
    }
  }

  onMount(() => void loadDialog());
</script>

{#if dialog.phase === "ready"}
  <dialog.Dialog {kind} shipped={dialog.shipped} {onClose} />
{:else if dialog.phase === "failed"}
  <Notice
    layout="floating"
    message={t("common.viewLoadFailed", t(kind === "license" ? "vaultSetup.licenseButton" : "settings.about.acknowledgmentsHeading"))}
    onRetry={loadDialog}
    copy={false}
    onDismiss={onClose}
  />
{/if}
