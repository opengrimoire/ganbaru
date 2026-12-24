import type { ChatChannelRead } from "$lib/chat/contracts";
import { parseChatChannel } from "$lib/chat/validation";
import { invokeCollaborationChange, readPrivateSettled, type PrivateSettled } from "./collaboration";
import { readRecord } from "$lib/utils/readers";

/**
 * Private channel creation lives apart from the collaboration client so screens that only read sharing state do not
 * load Chat channel validation.
 */

/** A created private channel and where its setup stands. */
export interface PrivateChannelCreated extends PrivateSettled {
  channel: ChatChannelRead;
}

/** Reads a created private channel. */
export function parsePrivateChannelCreated(value: unknown): PrivateChannelCreated {
  const record = readRecord(value, "private channel");
  const channel = parseChatChannel(record.channel, "private channel.channel");
  const settled = readPrivateSettled(record, "private channel");
  if (channel.conversationId !== settled.conversationId) {
    throw new Error("private channel.conversationId must name the channel's conversation");
  }
  return { ...settled, channel };
}

/**
 * Creates a private channel in a shared project and admits the project members it lists. Any project member who may manage
 * channels creates one from their desktop, which anchors it; the name must be free, and a setup that did not finish is
 * resumed with `finishPrivateConversation`.
 */
export function createPrivateChannel(
  projectId: string,
  name: string,
  topic: string,
  memberKeys: readonly string[],
): Promise<PrivateChannelCreated> {
  return invokeCollaborationChange("collaboration_create_private_channel", parsePrivateChannelCreated, {
    request: { projectId, name, topic, memberKeys: [...memberKeys] },
  });
}
