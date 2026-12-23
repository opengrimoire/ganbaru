import { syncServerDelivers } from "$lib/api/sync";
import type { ServerRole } from "./server-update";

/** The server whose update steps are shown, and what its commands depend on. */
export interface ServerUpdateRequest {
  role: ServerRole;
  /** The release the server should run, or null when none is known. */
  version: string | null;
  /** Whether a server with a full copy also delivers to other people, whose port its container keeps. */
  delivers: boolean;
}

/**
 * Completes an update request with what the vault says about its server, so the steps open with the right commands. A
 * failed read opens them without the delivery port.
 */
export async function loadServerUpdateRequest(role: ServerRole, version: string | null): Promise<ServerUpdateRequest> {
  if (role !== "anchor") return { role, version, delivers: false };
  try {
    return { role, version, delivers: await syncServerDelivers() };
  } catch (cause: unknown) {
    console.warn("whether the server delivers to other people could not be read", cause);
    return { role, version, delivers: false };
  }
}
