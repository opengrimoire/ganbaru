/**
 * What a person does by hand so that a server with a full copy also delivers to other people: the commands that open
 * its port, by how it was installed. They follow the "Deliver to other people" section of
 * `docs/platforms/server/README.md`, which stays their source of truth; a test checks every command against it.
 */

import {
  SERVER_DELIVERY_PORT,
  SERVER_DOCKER_REMOVE_COMMAND,
  SERVER_PORT,
  SERVER_SERVICE,
  serverDockerRunCommand,
  serverOpenPortCommand,
  type ServerInstallKind,
} from "./server-update";

/** The commands that open the delivery port. */
export interface ServerDeliveryPort {
  /** Publishes the port of a container, or null for a binary, which needs nothing. */
  publish: string | null;
  /** Allows the port in the machine's firewall, or null for Docker, which opens published ports by itself. */
  firewall: string | null;
}

const PODMAN_UNIT = `~/.config/containers/systemd/${SERVER_SERVICE}.container`;
const ALLOW_PORT = serverOpenPortCommand(SERVER_DELIVERY_PORT);

/** The commands that open the delivery port of a server installed as `kind`. Each works when it is repeated. */
export function serverDeliveryPort(kind: ServerInstallKind): ServerDeliveryPort {
  switch (kind) {
    case "podman":
      return {
        publish: [
          `sed -i -e '/^PublishPort=${SERVER_DELIVERY_PORT}:/d' -e 's/^PublishPort=${SERVER_PORT}:.*/&\\nPublishPort=${SERVER_DELIVERY_PORT}:${SERVER_DELIVERY_PORT}/' ${PODMAN_UNIT}`,
          "systemctl --user daemon-reload",
          `systemctl --user restart ${SERVER_SERVICE}`,
        ].join(" &&\n"),
        firewall: ALLOW_PORT,
      };
    case "docker":
      return {
        publish: [...SERVER_DOCKER_REMOVE_COMMAND.split(" && "), serverDockerRunCommand("anchor", true)].join(" &&\n"),
        firewall: null,
      };
    case "binary":
      return { publish: null, firewall: ALLOW_PORT };
  }
}

/** Name endings that only resolve inside one network. */
const LOCAL_NAME = /(^|\.)(local|lan|home|internal|home\.arpa|localhost)$/;
/** The octets that start a private, shared, link-local, or loopback IPv4 address. */
const LOCAL_IPV4 = /^(10|127|169\.254|192\.168|172\.(1[6-9]|2\d|3[01])|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7]))\./;
/** The digits that start a unique local, link-local, or loopback IPv6 address. */
const LOCAL_IPV6 = /^(f[cd][0-9a-f]{2}:|fe[89ab][0-9a-f]:|::1$)/;

/** The host of `address` in lower case, without its port, brackets, or a closing dot. */
function hostOf(address: string): string {
  const text = address.trim().toLowerCase();
  const bracketed = /^\[([^\]]*)\](:\d+)?$/.exec(text);
  if (bracketed) return bracketed[1];
  // Two colons or more make a bare IPv6 address, whose last group is no port.
  if ((text.match(/:/g)?.length ?? 0) > 1) return text;
  return text.replace(/:\d*$/, "").replace(/\.$/, "");
}

/** Whether only people on the same network or VPN as the server can reach `address`. */
export function isLocalServerAddress(address: string): boolean {
  const host = hostOf(address);
  if (host.includes(":")) return LOCAL_IPV6.test(host);
  if (/^[\d.]+$/.test(host)) return LOCAL_IPV4.test(host);
  return host.length > 0 && (LOCAL_NAME.test(host) || !host.includes("."));
}
