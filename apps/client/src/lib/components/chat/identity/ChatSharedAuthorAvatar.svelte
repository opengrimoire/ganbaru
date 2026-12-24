<script lang="ts">
  import Bot from "@lucide/svelte/icons/bot";
  import type { ChatMessageAuthorView } from "$lib/chat/timeline/organizational-message-model";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { personColor } from "$lib/components/sharing/person-color";

  /**
   * The avatar of a shared-space message author: the local profile for the reader, the person's contact or hue color
   * for another person, and the hue color with an agent badge for a published agent.
   */
  let { author, size = 34 }: { author: ChatMessageAuthorView; size?: number } = $props();
</script>

<span class="shared-author-avatar" class:left={author.kind !== "self" && "left" in author && author.left} aria-hidden="true">
  {#if author.kind === "self"}
    <LocalPersonAvatar {size} />
  {:else if author.kind === "person"}
    <SharePersonAvatar personKey={author.personKey} name={author.name} hue={author.hue} {size} />
  {:else if author.kind === "published_agent"}
    <PersonAvatar displayName={author.name} color={personColor(null, author.hue)} {size} />
    <span class="agent-badge"><Bot size={Math.max(10, Math.round(size * 0.36))} /></span>
  {:else}
    <PersonAvatar displayName={author.name} color={0} {size} />
  {/if}
</span>

<style>
  .shared-author-avatar { position: relative; display: inline-grid; flex: 0 0 auto; }
  .shared-author-avatar.left { opacity: 0.6; }
  .agent-badge {
    position: absolute;
    right: -3px;
    bottom: -3px;
    display: grid;
    place-items: center;
    padding: 1px;
    border-radius: 999px;
    background: var(--color-background);
    color: var(--color-muted-foreground);
  }
</style>
