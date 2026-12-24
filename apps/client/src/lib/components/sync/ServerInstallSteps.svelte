<script lang="ts" module>
  import type { ServerRole } from "$lib/sync/server-update";
  import ServerSetupCodeSteps, { SERVER_SETUP_CODE_STEP_COUNT } from "./ServerSetupCodeSteps.svelte";

  /** The steps that say where the server runs, what it runs with, and how to install it. */
  const INSTALL_STEP_COUNT = 3;

  /** How many steps come before the setup code is entered. The place is asked only when there is more than one. */
  export function serverInstallStepCount(roles: readonly ServerRole[]): number {
    return (roles.length > 1 ? INSTALL_STEP_COUNT : INSTALL_STEP_COUNT - 1) + SERVER_SETUP_CODE_STEP_COUNT;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { defaultServerSetupChoice } from "$lib/sync/server-setup";
  import ServerKindChoice from "./ServerKindChoice.svelte";
  import ServerPlaceChoice from "./ServerPlaceChoice.svelte";
  import ServerSetupButton from "./ServerSetupButton.svelte";

  /**
   * The steps toward a server before its setup code is entered: say where it runs and with what, install it, and print
   * the code for its address. The answers fill in the commands. A server that already runs needs only the last two.
   */
  let {
    roles,
    disabled = false,
  }: {
    /** The roles the server can run as here, the recommended one first. */
    roles: readonly ServerRole[];
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  let choice = $state(defaultServerSetupChoice(untrack(() => roles[0]) ?? "anchor"));
  let address = $state("");
  const total = $derived(serverInstallStepCount(roles) + 1);
  /** The number of the install step, which the steps that print the code follow. */
  const install = $derived(total - 1 - SERVER_SETUP_CODE_STEP_COUNT);
</script>

{#if roles.length > 1}
  <NumberedStep number={1} {total}>
    <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerPlaceChoice {roles} {disabled} bind:value={choice.role} /></div>
  </NumberedStep>
{/if}
<NumberedStep number={install - 1} {total}>
  <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerKindChoice {disabled} bind:value={choice.kind} /></div>
</NumberedStep>
<NumberedStep number={install} {total}>
  <p class="min-w-0 flex-1 pt-0.5 pb-4 text-sm leading-5 text-foreground">
    <ServerSetupButton inline label={t("sync.server.steps.install")} mode="install" {disabled} bind:choice />
    {roles.length > 1 ? t("sync.server.steps.installThere") : t("sync.server.steps.installWhere")}
  </p>
</NumberedStep>
<ServerSetupCodeSteps first={install + 1} {total} kind={choice.kind} role={choice.role} {disabled} bind:address />
