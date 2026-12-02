import type { ChatScheduledMessageRead, UtcTimestamp } from "$lib/chat/contracts";

/** When a scheduled message next posts: its pending occurrence, or the end of the quiet period that occurrence waits for. */
export function chatScheduledNextDelivery(
  message: Pick<ChatScheduledMessageRead, "scheduledFor" | "recurrence">,
): UtcTimestamp {
  const recurrence = message.recurrence;
  if (!recurrence) return message.scheduledFor;
  return recurrence.deferredUntil ?? recurrence.nextOccurrenceAt;
}

/** The scheduled message a summary names first: the first still waiting to post, else the first of a list that only failed. */
export function chatNextScheduledMessage<T extends Pick<ChatScheduledMessageRead, "state">>(
  messages: readonly T[],
): T | null {
  return messages.find((message) => message.state !== "failed") ?? messages[0] ?? null;
}

/** Formats a scheduled delivery instant with its weekday, date, and time in `locale`, or returns it as is when it does not parse. */
export function formatChatScheduledInstant(value: string, locale: string): string {
  const instant = new Date(value);
  if (!Number.isFinite(instant.getTime())) return value;
  return new Intl.DateTimeFormat(locale, {
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  }).format(instant);
}
