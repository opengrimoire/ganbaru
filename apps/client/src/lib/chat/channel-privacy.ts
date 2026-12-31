import type { ChannelPrivacyBlock, ScopeAccess, ShareBlock } from "$lib/api/collaboration";
import type { ChatChannelRead } from "$lib/chat/contracts";

/** Why the private switch of an existing channel can't change from here. */
export type FixedPrivacyReason =
  /** The project's default channel, which everyone in the project always reads. */
  | { kind: "general" }
  /** A private channel whose setup hasn't finished, so its admins can't open it yet. */
  | { kind: "settingUp" }
  /** The project isn't shared, so there is nobody to hide the channel from. */
  | { kind: "notShared" }
  /** The channel is already shared on its own, with people from outside the project. */
  | { kind: "sharedSeparately" }
  /** A channel that never was private, which can't become private from here. */
  | { kind: "blocked"; block: ShareBlock }
  /** A channel that has been private, which can't be opened or made private again from here. */
  | { kind: "channelBlocked"; block: ChannelPrivacyBlock };

/** What the private switch of an existing channel can do. */
export type ChannelPrivacy =
  | { phase: "loading" }
  | { phase: "fixed"; reason: FixedPrivacyReason }
  /** The channel is open and can be made private from here. */
  | { phase: "open" }
  /** The channel is private and can be opened to its project from here. */
  | { phase: "private" };

/**
 * What the private switch of `channel` can do.
 *
 * The channel and its access are read apart, so while one says that the channel is open and the other that it is
 * private, the switch waits for the slower read.
 *
 * @param projectShared Whether the channel's project is shared, null until that is read.
 * @param access The channel's own access, null until it is read.
 */
export function channelPrivacy(
  channel: Pick<ChatChannelRead, "isDefault" | "audience">,
  projectShared: boolean | null,
  access: Pick<ScopeAccess, "sharing" | "privateBlock" | "channelPrivacy"> | null,
): ChannelPrivacy {
  if (channel.isDefault) return { phase: "fixed", reason: { kind: "general" } };
  if (channel.audience === "held") return { phase: "fixed", reason: { kind: "settingUp" } };
  const isPrivate = channel.audience === "private";
  if (!isPrivate && projectShared === false) return { phase: "fixed", reason: { kind: "notShared" } };
  if (access === null || (!isPrivate && projectShared === null)) return { phase: "loading" };
  const own = access.channelPrivacy;
  if (own !== null) {
    if (own.opened === isPrivate) return { phase: "loading" };
    if (own.block !== null) return { phase: "fixed", reason: { kind: "channelBlocked", block: own.block } };
    return { phase: isPrivate ? "private" : "open" };
  }
  if (isPrivate) return { phase: "fixed", reason: { kind: "settingUp" } };
  if (access.sharing !== "private") return { phase: "fixed", reason: { kind: "sharedSeparately" } };
  if (access.privateBlock !== null) return { phase: "fixed", reason: { kind: "blocked", block: access.privateBlock } };
  return { phase: "open" };
}
