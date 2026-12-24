import type { Translate } from "$lib/i18n/translator.svelte";

/** Version of the phone notification labels file that the Rust side accepts. */
const PHONE_LABELS_VERSION = 1;

/**
 * The phone notification text in the app language. A background pass on Android runs without the
 * frontend, so it fills these templates; `{author}`, `{channel}`, `{count}`, and `{page}` mark
 * where its values go.
 */
export interface PhoneLabels {
  version: number;
  directTitle: string;
  mentionTitle: string;
  directFrom: string;
  mentionFrom: string;
  directMany: string;
  mentionMany: string;
  messageBody: string;
  unknownAuthor: string;
  noteMention: string;
  noteMentionUnknown: string;
  untitledPage: string;
  notePrivateBody: string;
  channelName: string;
  channelDescription: string;
}

const AUTHOR = "{author}";
const CHANNEL = "{channel}";
const COUNT = "{count}";
const PAGE = "{page}";

/**
 * Builds the phone notification templates from the catalog by passing placeholders as arguments.
 * @param t Translator for the current app language.
 */
export function buildPhoneLabels(t: Translate): PhoneLabels {
  return {
    version: PHONE_LABELS_VERSION,
    directTitle: t("chat.notifications.directTitle", AUTHOR),
    mentionTitle: t("chat.notifications.mentionTitle", AUTHOR, CHANNEL),
    directFrom: t("notifications.messages.directFrom", AUTHOR, COUNT),
    mentionFrom: t("notifications.messages.mentionFrom", AUTHOR, COUNT, CHANNEL),
    directMany: t("notifications.messages.direct", COUNT),
    mentionMany: t("notifications.messages.mention", COUNT, CHANNEL),
    messageBody: t("chat.notifications.messageBody"),
    unknownAuthor: t("chat.timeline.unknownAuthor"),
    noteMention: t("notifications.noteMention", AUTHOR),
    noteMentionUnknown: t("notifications.noteMentionUnknown"),
    untitledPage: t("notes.untitled"),
    notePrivateBody: t("notes.notification.privateBody", PAGE),
    channelName: t("notifications.phoneChannel.name"),
    channelDescription: t("notifications.phoneChannel.description"),
  };
}
