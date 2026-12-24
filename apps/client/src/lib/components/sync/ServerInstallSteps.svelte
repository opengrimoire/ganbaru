<script lang="ts" module>
  import type { ServerRole } from "$lib/sync/server-update";

  /** How many steps come before the setup code is entered. The place is asked only when there is more than one. */
  export function serverInstallStepCount(roles: readonly ServerRole[]): number {
    return roles.length > 1 ? 4 : 3;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { defaultServerSetupChoice, serverSetupCodeStep } from "$lib/sync/server-setup";
  import ServerKindChoice from "./ServerKindChoice.svelte";
  import ServerPlaceChoice from "./ServerPlaceChoice.svelte";
  import ServerSetupButton from "./ServerSetupButton.svelte";
  import ServerSetupCode from "./ServerSetupCode.svelte";

  /**
   * The steps toward a server before its setup code is entered: say where it runs and with what, install it, and print
   * the code. The answers fill in the commands of the last two. A server that already runs needs only the last one.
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
  const count = $derived(serverInstallStepCount(roles));
  const setupCode = $derived(serverSetupCodeStep(choice.kind, { role: choice.role, address }));
</script>

{#if roles.length > 1}
  <NumberedStep number={1} total={count + 1}>
    <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerPlaceChoice {roles} {disabled} bind:value={choice.role} /></div>
  </NumberedStep>
{/if}
<NumberedStep number={count - 2} total={count + 1}>
  <div class="min-w-0 flex-1 pt-0.5 pb-5"><ServerKindChoice {disabled} bind:value={choice.kind} /></div>
</NumberedStep>
<NumberedStep number={count - 1} total={count + 1}>
  <p class="min-w-0 flex-1 pt-0.5 pb-4 text-sm leading-5 text-foreground">
    <ServerSetupButton inline label={t("sync.server.steps.install")} mode="install" {disabled} bind:choice />
    {roles.length > 1 ? t("sync.server.steps.installThere") : t("sync.server.steps.installWhere")}
  </p>
</NumberedStep>
<NumberedStep number={count} total={count + 1}>
  <div class="min-w-0 flex-1 pt-0.5 pb-4"><ServerSetupCode command={setupCode.command} {disabled} bind:address /></div>
</NumberedStep>
