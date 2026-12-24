<script lang="ts">
  import { getLocalization, type TranslationKey } from "$lib/i18n/translator.svelte";
  import { DEFAULT_SERVER_INSTALL_KIND, SERVER_INSTALL_KINDS, type ServerInstallKind } from "$lib/sync/server-update";
  import ServerChoice from "./ServerChoice.svelte";

  /** What each way to install the server means, in the order the points are compared. */
  const POINTS = {
    podman: [
      "sync.serverSetup.kind.podman.updates",
      "sync.serverSetup.kind.podman.access",
      "sync.serverSetup.kind.podman.memory",
      "sync.serverSetup.kind.podman.version",
    ],
    docker: [
      "sync.serverSetup.kind.docker.updates",
      "sync.serverSetup.kind.docker.access",
      "sync.serverSetup.kind.docker.familiar",
      "sync.serverSetup.kind.docker.nas",
    ],
    binary: [
      "sync.serverSetup.kind.binary.updates",
      "sync.serverSetup.kind.binary.access",
      "sync.serverSetup.kind.binary.file",
    ],
  } as const satisfies Record<ServerInstallKind, readonly TranslationKey[]>;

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
      points: POINTS[id].map((key) => t(key)),
    })),
  );
</script>

<ServerChoice
  question={installed ? t("sync.serverSetup.kind.installedQuestion") : t("sync.serverSetup.kind.question")}
  {options}
  bind:value
  {disabled}
/>
