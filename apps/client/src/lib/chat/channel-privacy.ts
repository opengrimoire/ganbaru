import type { ScopeAccess, ShareBlock } from "$lib/api/collaboration";
import type { ChatChannelRead } from "$lib/chat/contracts";

/** Why the private switch of an existing channel can't change from here. */
export type FixedPrivacyReason =
  /** The project's default channel, which everyone in the project always reads. */
  | { kind: "general" }
  /** A private channel, which keeps the people it started with. */
  | { kind: "private" }
  /** The project isn't shared, so there is nobody to hide the channel from. */
  | { kind: "notShared" }
  /** The channel is already shared on its own, with people from outside the project. */
  | { kind: "sharedSeparately" }
  | { kind: "blocked"; block: ShareBlock };

/** What the private switch of an existing channel can do. */
export type ChannelPrivacy =
  | { phase: "loading" }
  | { phase: "fixed"; reason: FixedPrivacyReason }
  /** The channel is open and can be made private from here. */
  | { phase: "open" };

/**
 * What the private switch of `channel` can do.
 *
 * @param projectShared Whether the channel's project is shared, null until that is read.
 * @param access The channel's own access, null until it is read.
 */
export function channelPrivacy(
  channel: Pick<ChatChannelRead, "isDefault" | "audience">,
  projectShared: boolean | null,
  access: Pick<ScopeAccess, "sharing" | "privateBlock"> | null,
): ChannelPrivacy {
  if (channel.isDefault) return { phase: "fixed", reason: { kind: "general" } };
  if (channel.audience !== "project") return { phase: "fixed", reason: { kind: "private" } };
  if (projectShared === false) return { phase: "fixed", reason: { kind: "notShared" } };
  if (projectShared === null || access === null) return { phase: "loading" };
  if (access.sharing !== "private") return { phase: "fixed", reason: { kind: "sharedSeparately" } };
  if (access.privateBlock !== null) return { phase: "fixed", reason: { kind: "blocked", block: access.privateBlock } };
  return { phase: "open" };
}
