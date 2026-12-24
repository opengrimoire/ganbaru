import type { AcpRegistryAgentRead, AcpRegistryFamilyAgentRead, AcpRegistryRead } from "../contracts";
import {
  readArray,
  readBoolean,
  readIdentifier,
  readNonNegativeSafeInteger,
  readNullable,
  readRecord,
  readString,
  readStringArray,
} from "./readers";

/** Icons arrive as image data only, so no icon can make the app fetch an address. */
const ICON_DATA_URL_PREFIX = "data:image/svg+xml;base64,";

export function parseAcpRegistryRead(value: unknown): AcpRegistryRead {
  const label = "ACP registry";
  const record = readRecord(value, label);
  return {
    fetchedAtMs: readNonNegativeSafeInteger(record.fetchedAtMs, `${label}.fetchedAtMs`),
    stale: readBoolean(record.stale, `${label}.stale`),
    agents: readArray(record.agents, `${label}.agents`, parseAgent),
    familyAgents: readArray(record.familyAgents, `${label}.familyAgents`, parseFamilyAgent),
  };
}

/** Reads the registry's agent icons by agent id. */
export function parseAcpRegistryIcons(value: unknown): Record<string, string> {
  const label = "ACP registry icons";
  return Object.fromEntries(Object.entries(readRecord(value, label)).map(([id, icon]) => {
    const url = readString(icon, `${label}.${id}`);
    if (!url.startsWith(ICON_DATA_URL_PREFIX)) throw new Error(`${label}.${id} must be image data`);
    return [id, url];
  }));
}

function parseAgent(value: unknown, label: string): AcpRegistryAgentRead {
  const record = readRecord(value, label);
  return {
    id: readIdentifier(record.id, `${label}.id`),
    name: readString(record.name, `${label}.name`),
    version: readString(record.version, `${label}.version`),
    description: readString(record.description, `${label}.description`),
    authors: readStringArray(record.authors, `${label}.authors`),
    license: readNullable(record.license, `${label}.license`, readString),
    pageUrl: readNullable(record.pageUrl, `${label}.pageUrl`, readHttpsPage),
    installedPath: readNullable(record.installedPath, `${label}.installedPath`, readString),
    program: readString(record.program, `${label}.program`),
    launchArguments: readStringArray(record.launchArguments, `${label}.launchArguments`),
    environment: Object.fromEntries(
      Object.entries(readRecord(record.environment, `${label}.environment`)).map(([name, entry]) =>
        [name, readString(entry, `${label}.environment.${name}`)]),
    ),
    installCommand: readNullable(record.installCommand, `${label}.installCommand`, readString),
  };
}

function parseFamilyAgent(value: unknown, label: string): AcpRegistryFamilyAgentRead {
  const record = readRecord(value, label);
  return {
    id: readIdentifier(record.id, `${label}.id`),
    name: readString(record.name, `${label}.name`),
    familyId: readIdentifier(record.familyId, `${label}.familyId`),
  };
}

function readHttpsPage(value: unknown, label: string): string {
  const url = readString(value, label);
  if (!url.startsWith("https://")) throw new Error(`${label} must use https`);
  return url;
}
