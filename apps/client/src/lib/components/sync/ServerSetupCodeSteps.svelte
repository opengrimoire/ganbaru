<script lang="ts" module>
  /** How many steps this component renders. */
  export const SERVER_SETUP_CODE_STEP_COUNT = 2;
</script>

<script lang="ts">
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { serverSetupCodeCommand } from "$lib/sync/server-setup";
  import type { ServerInstallKind, ServerRole } from "$lib/sync/server-update";

  /**
   * The steps that print a running server's setup code: enter the address its devices reach it at, which fills in the
   * command, then run the command.
   */
  let {
    first,
    total,
    kind,
    role,
    address = $bindable(),
    disabled = false,
  }: {
    /** The number of the address step. */
    first: number;
    total: number;
    kind: ServerInstallKind;
    role: ServerRole;
    address: string;
    disabled?: boolean;
  } = $props();

  /** An address on a home network, which reads the same in every language. */
  const EXAMPLE_ADDRESS = "192.168.1.20";
  const id = $props.id();
  const { t } = getLocalization();
</script>

<NumberedStep number={first} {total}>
  <div class="min-w-0 flex-1 pt-0.5 pb-5">
    <label class="block text-sm leading-5 text-foreground" for={`${id}-address`}>{t("sync.serverSetup.steps.address")}</label>
    <input
      id={`${id}-address`}
      class="field mt-2 h-8 w-full px-3 font-mono text-sm"
      type="text"
      dir="ltr"
      autocomplete="off"
      autocapitalize="off"
      spellcheck="false"
      placeholder={EXAMPLE_ADDRESS}
      data-server-address
      {disabled}
      bind:value={address}
    />
  </div>
</NumberedStep>
<NumberedStep number={first + 1} {total}>
  <div class="min-w-0 flex-1 pt-0.5 pb-5">
    <p class="text-sm leading-5 text-foreground">{t("sync.serverSetup.steps.setupCode")}</p>
    <CommandBox class="mt-2" command={serverSetupCodeCommand(kind, role, address)} />
  </div>
</NumberedStep>
