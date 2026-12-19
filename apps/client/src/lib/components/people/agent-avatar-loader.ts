import { createLazyComponentLoader } from "$lib/lazy-component-loader";

export type ChatParticipantAvatarComponent = typeof import("$lib/components/chat/identity/ChatParticipantAvatar.svelte").default;

/** Keeps the Chat avatar, and the Chat store it reads model icons from, out of the shells that host people pickers. */
const loader = createLazyComponentLoader<"avatar", ChatParticipantAvatarComponent>({
  avatar: () => import("$lib/components/chat/identity/ChatParticipantAvatar.svelte"),
});

/** Loads and caches the Chat participant avatar constructor. */
export function loadChatParticipantAvatar(): Promise<ChatParticipantAvatarComponent> {
  return loader.load("avatar");
}
