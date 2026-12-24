<script lang="ts">
  import { getLocalization, type TranslationKey } from "$lib/i18n/translator.svelte";
  import { DEFAULT_SERVER_VPN, SERVER_VPNS, type ServerVpn } from "$lib/sync/server-setup";
  import ServerChoice from "./ServerChoice.svelte";

  /** What each VPN means, in the order the points are compared. */
  const POINTS = {
    tailscale: [
      "sync.serverSetup.vpn.tailscale.price",
      "sync.serverSetup.vpn.tailscale.privacy",
      "sync.serverSetup.vpn.tailscale.source",
      "sync.serverSetup.vpn.tailscale.nas",
    ],
    netbird: [
      "sync.serverSetup.vpn.netbird.price",
      "sync.serverSetup.vpn.netbird.privacy",
      "sync.serverSetup.vpn.netbird.source",
    ],
    other: ["sync.serverSetup.vpn.other.familiar", "sync.serverSetup.vpn.other.setup"],
  } as const satisfies Record<ServerVpn, readonly TranslationKey[]>;

  /** Asks which VPN connects the devices to a server at home, which decides how to find the address it has there. */
  let {
    value = $bindable(),
    disabled = false,
  }: {
    value: ServerVpn;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  const options = $derived(
    SERVER_VPNS.map((id) => ({
      id,
      label: t(`sync.serverSetup.vpn.${id}.label`),
      remark: id === DEFAULT_SERVER_VPN ? t("sync.serverSetup.recommended") : undefined,
      points: POINTS[id].map((key) => t(key)),
    })),
  );
</script>

<ServerChoice question={t("sync.serverSetup.vpn.question")} {options} bind:value {disabled} />
