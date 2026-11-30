import type { ScopeAccess } from "$lib/api/collaboration";
import type { AccessRead } from "$lib/components/sharing/access-read";

/** Whether the viewer may post in a channel, as the native guard judges it in the channel's home space. */
export type ChannelPosting = "allowed" | "view_only";

/** The access a read last answered: the loaded one, or the last one while the same scope reloads. */
function knownAccess(read: AccessRead): ScopeAccess | null {
  if (read.phase === "loaded") return read.access;
  if (read.phase === "loading" && read.previous?.kind === "access") return read.previous.access;
  return null;
}

/**
 * Whether the viewer may post in a channel, from the read of the channel's own access and, for a project channel, the
 * read of its project's access. Posting needs `comment` in the space the channel's conversation lives in: the channel's
 * own space when it is shared on its own, otherwise its project's. Only a known shared answer without `comment` blocks
 * posting; a read that has not answered, failed, answers `desktop_only`, or answers private or pending leaves the
 * composer enabled, and the native guard still refuses a post the person may not make.
 */
export function channelPosting(channelRead: AccessRead, projectRead: AccessRead | null): ChannelPosting {
  const channel = knownAccess(channelRead);
  if (channel === null) return "allowed";
  const home = channel.sharing === "private" && projectRead !== null ? knownAccess(projectRead) : channel;
  if (home === null || home.sharing !== "shared") return "allowed";
  return home.isOwner || home.ownCapabilities.includes("comment") ? "allowed" : "view_only";
}
