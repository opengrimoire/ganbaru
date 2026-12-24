<script lang="ts">
  import StepsDialog from "$lib/components/ui/StepsDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ServerSetupChoice } from "$lib/sync/server-setup";
  import ServerSetupSteps from "./ServerSetupSteps.svelte";

  /** How to install a server and print its setup code, above a screen that takes the code without the steps around it. */
  let {
    choice = $bindable(),
    onClose,
  }: {
    choice: ServerSetupChoice;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  let steps = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
</script>

<StepsDialog
  title={t("sync.serverSetup.title")}
  layer="second"
  size="wide"
  routeKey={(event) => steps?.handleKeydown(event) ?? false}
  {onClose}
>
  <ServerSetupSteps bind:this={steps} roles={[choice.role]} bind:choice />
</StepsDialog>
