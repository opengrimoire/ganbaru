<script lang="ts">
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { defaultServerSetupChoice } from "$lib/sync/server-setup";
  import type { ServerRole } from "$lib/sync/server-update";
  import ServerSetupButton from "./ServerSetupButton.svelte";

  /**
   * The first two of three steps toward a server: install it, and print the setup code the third step asks for. Both
   * screens keep the same choices, so the code's command fits the server just installed.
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
  let choice = $derived(defaultServerSetupChoice(roles[0] ?? "anchor"));
</script>

<NumberedStep number={1} total={3}>
  <p class="min-w-0 flex-1 pt-0.5 pb-4 text-sm leading-5 text-foreground">
    <ServerSetupButton inline label={t("sync.server.steps.install")} mode="install" {roles} {disabled} bind:choice />
    {t("sync.server.steps.installWhere")}
  </p>
</NumberedStep>
<NumberedStep number={2} total={3}>
  <p class="min-w-0 flex-1 pt-0.5 pb-4 text-sm leading-5 text-foreground">
    <ServerSetupButton inline label={t("sync.server.steps.printCode")} mode="code" {roles} {disabled} bind:choice />
    {t("sync.server.steps.printCodeWhere")}
  </p>
</NumberedStep>
