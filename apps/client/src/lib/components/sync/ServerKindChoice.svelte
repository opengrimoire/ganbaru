<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { DEFAULT_SERVER_INSTALL_KIND, SERVER_INSTALL_KINDS, type ServerInstallKind } from "$lib/sync/server-update";
  import ServerChoice from "./ServerChoice.svelte";

  /** Asks how the server is installed, which decides the commands that install it and print its setup code. */
  let {
    value = $bindable(),
    installed = false,
    disabled = false,
  }: {
    value: ServerInstallKind;
    /** Whether the server already runs, so the question asks for a fact instead of a decision. */
    installed?: boolean;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  const options = $derived(
    SERVER_INSTALL_KINDS.map((id) => ({
      id,
      label: t(`sync.serverSetup.kind.${id}.label`),
      remark: !installed && id === DEFAULT_SERVER_INSTALL_KIND ? t("sync.serverSetup.kind.recommended") : undefined,
      points: [
        t(`sync.serverSetup.kind.${id}.updates`),
        ...(id === "podman" ? [t("sync.serverSetup.kind.podman.access")] : []),
        t(`sync.serverSetup.kind.${id}.advantage`),
        t(`sync.serverSetup.kind.${id}.needs`),
      ],
    })),
  );
</script>

<ServerChoice
  question={installed ? t("sync.serverSetup.kind.installedQuestion") : t("sync.serverSetup.kind.question")}
  {options}
  bind:value
  {disabled}
/>
