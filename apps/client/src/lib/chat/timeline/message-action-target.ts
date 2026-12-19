import type { Component } from "svelte";
import type { ChatMessageRead, ChatScheduledMessageRead } from "$lib/chat/contracts";
import type { TimelineMessageRow } from "./model";

export type ChatMessageActionTargetKind = "organizational" | "execution" | "scheduled";

export interface ChatMessageActionTarget {
  kind: ChatMessageActionTargetKind;
  sourceId: string;
  copyText: string;
}

/** A toolbar button that a surface supplies beyond the shared reaction, copy, and more actions. */
export interface ChatMessageCustomAction {
  /** Stable identifier, also exposed as `data-message-action` for tests and styling. */
  id: string;
  /** Accessible name and tooltip. */
  label: string;
  icon: Component<{ size?: number }>;
  disabled?: boolean;
  onSelect: () => void;
}

/** The more menu's actions on a message the local person wrote. */
export interface ChatOwnMessageActions {
  /** Loads the message into the composer to save a new revision. */
  onEdit: () => void;
  /** Asks to confirm, then deletes the message. */
  onDelete: () => void;
}

/** One toolbar entry: a shared action by name, or a surface's own button. */
export type ChatMessageToolbarAction = "reaction" | "copy" | "more" | ChatMessageCustomAction;

/** The actions of a posted message, in toolbar order. */
export const DEFAULT_MESSAGE_TOOLBAR_ACTIONS: readonly ChatMessageToolbarAction[] = ["reaction", "copy", "more"];

/** The actions of a direct message someone else wrote. */
export const DIRECT_MESSAGE_TOOLBAR_ACTIONS: readonly ChatMessageToolbarAction[] = ["reaction", "copy"];

/** The actions of a direct message in a conversation whose other person the reader blocked, which takes no reactions. */
export const BLOCKED_DIRECT_MESSAGE_TOOLBAR_ACTIONS: readonly ChatMessageToolbarAction[] = ["copy"];

/** The actions of a direct message the local person wrote, whose more menu edits or deletes it. */
export const OWN_DIRECT_MESSAGE_TOOLBAR_ACTIONS: readonly ChatMessageToolbarAction[] = ["reaction", "copy", "more"];

/** Creates the shared action target for a durable organizational message. */
export function organizationalMessageActionTarget(
  message: Pick<ChatMessageRead, "itemId" | "normalizedMarkdown">,
): ChatMessageActionTarget {
  return {
    kind: "organizational",
    sourceId: message.itemId,
    copyText: message.normalizedMarkdown,
  };
}

/** Creates the shared action target for a provider execution message. */
export function executionMessageActionTarget(
  message: Pick<TimelineMessageRow, "id" | "markdown">,
): ChatMessageActionTarget {
  return {
    kind: "execution",
    sourceId: message.id,
    copyText: message.markdown,
  };
}

/** Creates the shared action target for a message waiting to be sent. */
export function scheduledMessageActionTarget(
  message: Pick<ChatScheduledMessageRead, "id" | "normalizedMarkdown">,
): ChatMessageActionTarget {
  return {
    kind: "scheduled",
    sourceId: message.id,
    copyText: message.normalizedMarkdown,
  };
}
