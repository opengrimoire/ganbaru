/**
 * The steps that set up a self-hosted Ganbaru server and print the code that adds it to a vault. The commands follow
 * `docs/platforms/server/README.md`, which stays their source of truth; a test checks every command against it.
 */

import {
  DEFAULT_SERVER_INSTALL_KIND,
  SERVER_ARCHITECTURES,
  SERVER_IMAGE,
  SERVER_PORT,
  SERVER_SERVICE,
  serverBinaryCommands,
  serverDockerRunCommand,
  serverOpenPortCommand,
  type ServerArchitecture,
  type ServerInstallKind,
  type ServerInstallTarget,
  type ServerRole,
} from "./server-update";

/** What one step asks for, which names its localized sentence. */
export type ServerSetupStepId =
  | "podmanFiles"
  | "podmanStart"
  | "dockerFolder"
  | "dockerRun"
  | "binaryDownload"
  | "binaryInstall"
  | "binaryService"
  | "binaryStart"
  | "openPort";

/** One step of a server setup, with the command to run. */
export interface ServerSetupStep {
  id: ServerSetupStepId;
  command: string;
}

/** What the user said about the server, which fills in the commands that install it and print its setup code. */
export interface ServerSetupChoice {
  role: ServerRole;
  kind: ServerInstallKind;
  architecture: ServerArchitecture;
}

/** The choice a screen starts from, for a server that runs as `role`. */
export function defaultServerSetupChoice(role: ServerRole): ServerSetupChoice {
  return { role, kind: DEFAULT_SERVER_INSTALL_KIND, architecture: SERVER_ARCHITECTURES[0] };
}

/** Where the devices reach a server at home from: its own network, or anywhere through a VPN. */
export type ServerReach = "home" | "anywhere";

/** The VPNs that can connect the devices to a server at home, the recommended one first. */
export const SERVER_VPNS = ["netbird", "tailscale", "headscale", "wireguard", "other"] as const;
export type ServerVpn = (typeof SERVER_VPNS)[number];
export const DEFAULT_SERVER_VPN: ServerVpn = SERVER_VPNS[0];

/**
 * The command that prints the address a server has on its own network, and nothing else. It reads the route toward a
 * public address without sending anything, so addresses of containers and other virtual networks stay out.
 */
const HOME_ADDRESS_COMMAND = String.raw`ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p'`;

const TAILSCALE_ADDRESS_COMMAND = "tailscale ip -4";

/**
 * The command that prints the address devices reach a server at home with, on its own network or in each VPN.
 * WireGuard has none because its owner picks the address, and the commands of another VPN are not known here.
 */
export const SERVER_ADDRESS_COMMANDS = {
  home: HOME_ADDRESS_COMMAND,
  netbird: "netbird status --ipv4",
  tailscale: TAILSCALE_ADDRESS_COMMAND,
  // Headscale replaces the company's server and keeps the Tailscale apps.
  headscale: TAILSCALE_ADDRESS_COMMAND,
  wireguard: null,
  other: null,
} as const satisfies Record<"home" | ServerVpn, string | null>;

/** The placeholder the server guide writes in place of the server's address. */
export const SERVER_ADDRESS_PLACEHOLDER = "<address>";

const HOST_WITH_OPTIONAL_PORT = /^(?:[0-9A-Za-z](?:[0-9A-Za-z.-]*[0-9A-Za-z])?|\[[0-9A-Fa-f:.]+\])(:\d{1,5})?$/;
const BARE_IPV6 = /^[0-9A-Fa-f.]*:[0-9A-Fa-f.]*:[0-9A-Fa-f:.]*$/;

/**
 * The endpoint a setup code names for `address`, with the default port unless it has one. An address that could change
 * the command keeps the guide's placeholder.
 */
export function serverSetupEndpoint(address: string): string {
  const trimmed = address.trim();
  if (BARE_IPV6.test(trimmed)) return `[${trimmed}]:${SERVER_PORT}`;
  const match = HOST_WITH_OPTIONAL_PORT.exec(trimmed);
  if (!match) return `${SERVER_ADDRESS_PLACEHOLDER}:${SERVER_PORT}`;
  return match[1] ? trimmed : `${trimmed}:${SERVER_PORT}`;
}

/** The command that writes `lines` to a file through a quoted heredoc, so the shell expands nothing in them. */
function writeFile(command: string, lines: readonly string[]): string {
  return [`${command} <<'EOF'`, ...lines, "EOF"].join("\n");
}

/**
 * Joins commands so each runs only after the one before it worked. The shell reads all of them before it runs the
 * first, so a password prompt never takes a pasted line.
 */
function inOrder(...commands: readonly string[]): string {
  return commands.join(" &&\n");
}

function podmanUnit(role: ServerRole): string[] {
  return [
    "[Container]",
    `ContainerName=${SERVER_SERVICE}`,
    `Image=${SERVER_IMAGE}`,
    `Exec=${role}`,
    `PublishPort=${SERVER_PORT}:${SERVER_PORT}`,
    "Volume=%h/ganbaru-server:/data:Z",
    "UserNS=keep-id:uid=65532,gid=65532",
    "AutoUpdate=registry",
    "",
    "[Service]",
    "Restart=always",
    "",
    "[Install]",
    "WantedBy=default.target",
  ];
}

function systemdUnit(role: ServerRole): string[] {
  return [
    "[Unit]",
    "Description=Ganbaru server",
    "After=network-online.target",
    "Wants=network-online.target",
    "",
    "[Service]",
    `User=${SERVER_SERVICE}`,
    "StateDirectory=ganbaru-server",
    "StateDirectoryMode=0700",
    "Environment=GANBARU_SERVER_DATA_DIR=/var/lib/ganbaru-server",
    `ExecStart=/usr/local/bin/ganbaru-server ${role}`,
    "Restart=on-failure",
    "OOMPolicy=continue",
    "NoNewPrivileges=true",
    "PrivateTmp=true",
    "ProtectHome=true",
    "ProtectSystem=strict",
    "",
    "[Install]",
    "WantedBy=multi-user.target",
  ];
}

/** How each kind of install runs the server program to print a setup code. */
const SETUP_RUNNERS: Record<ServerInstallKind, string> = {
  podman: `podman exec ${SERVER_SERVICE} /usr/local/bin/ganbaru-server`,
  docker: `sudo docker exec ${SERVER_SERVICE} /usr/local/bin/ganbaru-server`,
  binary: `sudo -u ${SERVER_SERVICE} GANBARU_SERVER_DATA_DIR=/var/lib/ganbaru-server ganbaru-server`,
};

/**
 * The command that prints a setup code on a server installed as `kind`.
 *
 * @param address The address devices reach the server at, as the user typed it.
 */
export function serverSetupCodeCommand(kind: ServerInstallKind, role: ServerRole, address: string): string {
  return `${SETUP_RUNNERS[kind]} ${role} setup --endpoint ${serverSetupEndpoint(address)}`;
}

/**
 * Lists the steps that install a server as `kind` and start it. Docker opens its published port by itself, so only
 * the other kinds have a firewall step.
 */
export function serverInstallSteps(kind: ServerInstallKind, target: ServerInstallTarget): ServerSetupStep[] {
  const openPort: ServerSetupStep = { id: "openPort", command: serverOpenPortCommand(SERVER_PORT) };
  switch (kind) {
    case "podman":
      return [
        {
          id: "podmanFiles",
          command: inOrder(
            "mkdir -p -m 700 ~/ganbaru-server ~/.config/containers/systemd",
            writeFile("cat > ~/.config/containers/systemd/ganbaru-server.container", podmanUnit(target.role)),
          ),
        },
        {
          id: "podmanStart",
          command: inOrder(
            "systemctl --user daemon-reload",
            `systemctl --user start ${SERVER_SERVICE}`,
            'sudo loginctl enable-linger "$USER"',
            "systemctl --user enable --now podman-auto-update.timer",
          ),
        },
        openPort,
      ];
    case "docker":
      return [
        { id: "dockerFolder", command: "sudo install -d -o 65532 -g 65532 -m 700 /srv/ganbaru-server" },
        { id: "dockerRun", command: serverDockerRunCommand(target.role, false) },
      ];
    case "binary": {
      const binary = serverBinaryCommands(target);
      return [
        { id: "binaryDownload", command: binary.download },
        {
          id: "binaryInstall",
          command: inOrder(
            binary.install,
            `sudo useradd --system --home-dir /var/lib/ganbaru-server --shell /usr/sbin/nologin ${SERVER_SERVICE}`,
          ),
        },
        {
          id: "binaryService",
          command: writeFile("sudo tee /etc/systemd/system/ganbaru-server.service >/dev/null", systemdUnit(target.role)),
        },
        { id: "binaryStart", command: inOrder("sudo systemctl daemon-reload", `sudo systemctl enable --now ${SERVER_SERVICE}`) },
        openPort,
      ];
    }
  }
}
