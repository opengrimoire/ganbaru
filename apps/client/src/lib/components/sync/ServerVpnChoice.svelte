<script lang="ts">
  import { getLocalization, type TranslationKey } from "$lib/i18n/translator.svelte";
  import { DEFAULT_SERVER_VPN, SERVER_VPNS, type ServerVpn } from "$lib/sync/server-setup";
  import ServerChoice from "./ServerChoice.svelte";

  /** What each VPN means, in the order the points are compared. */
  const POINTS = {
    netbird: [
      "sync.serverSetup.vpn.netbird.price",
      "sync.serverSetup.vpn.netbird.privacy",
      "sync.serverSetup.vpn.netbird.source",
    ],
    tailscale: [
      "sync.serverSetup.vpn.tailscale.price",
      "sync.serverSetup.vpn.tailscale.privacy",
      "sync.serverSetup.vpn.tailscale.source",
    ],
    headscale: [
      "sync.serverSetup.vpn.headscale.price",
      "sync.serverSetup.vpn.headscale.apps",
      "sync.serverSetup.vpn.headscale.needs",
    ],
    wireguard: [
      "sync.serverSetup.vpn.wireguard.price",
      "sync.serverSetup.vpn.wireguard.source",
      "sync.serverSetup.vpn.wireguard.setup",
    ],
    other: ["sync.serverSetup.vpn.other.works", "sync.serverSetup.vpn.other.fails"],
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

<ServerChoice question={t("sync.serverSetup.vpn.question")} help={t("sync.serverSetup.vpn.help")} {options} bind:value {disabled} />
