<script lang="ts">
  import type { ComponentProps } from "svelte";
  import ChatPrivateConversationsSection, { type PrivateRowArgs } from "./ChatPrivateConversationsSection.svelte";

  let { pickerOpen = $bindable(false), ...props }: Omit<ComponentProps<typeof ChatPrivateConversationsSection>, "privateRow"> = $props();
</script>

{#snippet privateRow(row: PrivateRowArgs)}
  <div data-private-conversation-id={row.conversationId ?? undefined} data-private-start-id={row.startId ?? undefined}>
    {#if row.onOpen}
      <button type="button" class="test-row" aria-current={row.selected ? "page" : undefined} onclick={row.onOpen}>{row.title}</button>
    {:else}
      <span>{row.title}</span>
    {/if}
    {#if row.blocked}<span data-direct-blocked></span>{:else if row.unreadCount > 0}<span data-direct-unread>{row.unreadCount}</span>{/if}
    {#if row.extra}{@render row.extra()}{/if}
    {#each row.actions as action (action.kind)}
      <button type="button" class="test-action" data-action={action.kind} onclick={action.run}>{action.label}</button>
    {/each}
  </div>
{/snippet}

<ChatPrivateConversationsSection {...props} bind:pickerOpen {privateRow} />
