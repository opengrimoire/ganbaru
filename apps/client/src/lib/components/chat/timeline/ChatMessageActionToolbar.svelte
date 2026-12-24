<script lang="ts">
  import { getWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import MonitorSmartphone from "@lucide/svelte/icons/monitor-smartphone";
  import Pencil from "@lucide/svelte/icons/pencil";
  import SmilePlus from "@lucide/svelte/icons/face-slightly-smiling-plus";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { onDestroy } from "svelte";
  import { loadChatMessageProvenance, type ChatMessageProvenance } from "$lib/api/chat/provenance";
  import type { SyncDeviceRef } from "$lib/api/sync";
  import type IconPicker from "$lib/components/icon-picker/IconPicker.svelte";
  import {
    DEFAULT_MESSAGE_TOOLBAR_ACTIONS,
    type ChatMessageActionTarget,
    type ChatOwnMessageActions,
    type ChatMessageToolbarAction,
  } from "$lib/chat/timeline/message-action-target";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { LocalizedError } from "$lib/i18n/user-errors";
  import { syncDeviceName } from "$lib/sync/status";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { writeTextToClipboard } from "$lib/utils/clipboard";
  import { portal } from "$lib/utils/portal";

  let {
    target,
    visible = false,
    placement = "participant-header",
    actions = DEFAULT_MESSAGE_TOOLBAR_ACTIONS,
    ownMessageActions = null,
    onReact,
    onError,
  }: {
    target: ChatMessageActionTarget;
    visible?: boolean;
    placement?: "participant-header" | "grouped-message";
    /** The buttons in toolbar order; the reaction button also needs `onReact`. */
    actions?: readonly ChatMessageToolbarAction[];
    /** Edit and Delete for a message the local person wrote, which turn the more button into a menu. */
    ownMessageActions?: ChatOwnMessageActions | null;
    /** Adds or removes the local person's reaction; the reaction button shows only when it is given. */
    onReact?: (value: string) => void;
    onError?: (error: unknown) => void;
  } = $props();

  const { t } = getLocalization();
  let copied = $state(false);
  let copiedResetTimer: ReturnType<typeof setTimeout> | null = null;
  let ReactionPicker = $state<typeof IconPicker | null>(null);
  let reactionPickerValue = $state("emoji:👍");
  let moreButton = $state<HTMLButtonElement>();
  let provenance = $state<ChatMessageProvenance | null>(null);
  let provenanceRequest = 0;
  let menuOpen = $state(false);
  const hasProvenance = $derived(target.kind === "organizational");

  function reportError(error: unknown): void {
    if (onError) {
      onError(error);
      return;
    }
    console.error("Could not complete Chat message action", error);
  }

  async function copyMessage(): Promise<void> {
    try {
      await writeTextToClipboard(target.copyText);
      copied = true;
      if (copiedResetTimer) clearTimeout(copiedResetTimer);
      copiedResetTimer = setTimeout(() => {
        copied = false;
        copiedResetTimer = null;
      }, 2_000);
    } catch (error: unknown) {
      reportError(error);
    }
  }

  async function openReactionPicker(): Promise<void> {
    if (ReactionPicker) return;
    try {
      ReactionPicker = (await import("$lib/components/icon-picker/IconPicker.svelte")).default;
    } catch (error: unknown) {
      reportError(error);
    }
  }

  function toggleReaction(value: string): void {
    reactionPickerValue = value;
    onReact?.(value);
  }

  function closeSentFrom(): void {
    provenanceRequest += 1;
    provenance = null;
  }

  /**
   * Opens the devices that sealed the message and last edited it; a message without a sync
   * record opens nothing, and a failed lookup goes to the error path of the surrounding view.
   */
  async function toggleSentFrom(): Promise<void> {
    if (provenance) {
      closeSentFrom();
      return;
    }
    provenanceRequest += 1;
    const request = provenanceRequest;
    try {
      const loaded = await loadChatMessageProvenance(target.sourceId);
      const known = loaded.devices.length > 0 || loaded.lastEditedBy.length > 0;
      if (request === provenanceRequest && known) provenance = loaded;
    } catch (error: unknown) {
      if (request === provenanceRequest) {
        reportError(new LocalizedError(t("chat.organization.sentFromFailed"), { cause: error }));
      }
    }
  }

  function closeMenu(): void {
    menuOpen = false;
  }

  /** Opens the own-message menu, or the Sent from devices when the message offers no menu. */
  function selectMore(): void {
    if (ownMessageActions) {
      if (provenance) closeSentFrom();
      menuOpen = !menuOpen;
      return;
    }
    if (hasProvenance) void toggleSentFrom();
  }

  /** Closes the menu, then runs the chosen action. */
  function runMenuAction(action: () => void): void {
    closeMenu();
    action();
  }

  /** Whether the pane is on screen; a kept hidden pane takes no keys. */
  const paneShown = getWorkspacePaneShown();
  function handleWindowKeydown(event: KeyboardEvent): void {
    if (!paneShown()) return;
    if (event.key !== "Escape") return;
    if (menuOpen) closeMenu();
    else if (provenance) closeSentFrom();
  }

  onDestroy(() => {
    provenanceRequest += 1;
    if (copiedResetTimer) clearTimeout(copiedResetTimer);
  });
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="message-action-controls surface-floating"
  class:visible
  class:grouped-message={placement === "grouped-message"}
  data-message-action-kind={target.kind}
  data-message-action-source-id={target.sourceId}
>
  {#each actions as action (typeof action === "string" ? action : action.id)}
    {#if action === "reaction"}
      {#if onReact}
        {#if ReactionPicker}
          <ReactionPicker
            value={reactionPickerValue}
            onChange={toggleReaction}
            ariaLabel={t("chat.organization.addReaction")}
            showIcons={false}
            showUpload={false}
            showRemove={false}
            initiallyOpen
          >
            {#snippet trigger({ open, toggle, panelId })}
              <button
                type="button"
                class="message-action-button"
                class:active={open}
                aria-label={t("chat.organization.addReaction")}
                aria-haspopup="dialog"
                aria-expanded={open}
                aria-controls={panelId}
                data-app-tooltip={t("chat.organization.addReaction")}
                onclick={toggle}
              ><SmilePlus size={14} /></button>
            {/snippet}
          </ReactionPicker>
        {:else}
          <button
            type="button"
            class="message-action-button"
            aria-label={t("chat.organization.addReaction")}
            data-app-tooltip={t("chat.organization.addReaction")}
            onclick={() => void openReactionPicker()}
          ><SmilePlus size={14} /></button>
        {/if}
      {/if}
    {:else if action === "copy"}
      <button
        type="button"
        class="message-action-button"
        class:copied
        aria-label={copied ? t("chat.timeline.copied") : t("chat.timeline.copy")}
        title={copied ? t("chat.timeline.copied") : t("chat.timeline.copy")}
        data-message-action="copy"
        data-app-tooltip-keep-on-click="true"
        onclick={() => void copyMessage()}
      >{#if copied}<Check size={13} />{:else}<Copy size={13} />{/if}</button>
    {:else if action === "more"}
      <button
        bind:this={moreButton}
        type="button"
        class="message-action-button"
        class:active={provenance !== null || menuOpen}
        aria-label={t("chat.moreActions")}
        aria-haspopup={ownMessageActions ? "menu" : hasProvenance ? "dialog" : undefined}
        aria-expanded={ownMessageActions ? menuOpen : hasProvenance ? provenance !== null : undefined}
        data-message-action="more"
        data-app-tooltip={t("chat.moreActions")}
        onclick={ownMessageActions || hasProvenance ? selectMore : undefined}
      ><EllipsisVertical size={14} /></button>
    {:else}
      {@const Icon = action.icon}
      <button
        type="button"
        class="message-action-button"
        aria-label={action.label}
        data-app-tooltip={action.label}
        data-message-action={action.id}
        disabled={action.disabled}
        onclick={action.onSelect}
      ><Icon size={14} /></button>
    {/if}
  {/each}
</div>

{#snippet deviceSection(label: string, devices: readonly SyncDeviceRef[])}
  <p class="menu-label">{label}</p>
  <ul>
    {#each devices as device (device.deviceId)}
      <li class="sent-from-device text-panel">{syncDeviceName(device, t("chat.conflict.thisDevice"), t("chat.conflict.otherDevice"))}</li>
    {/each}
  </ul>
{/snippet}

{#if menuOpen && ownMessageActions}
  {@const own = ownMessageActions}
  <div
    use:portal
    use:anchoredPopover={{ anchor: moreButton, onOutside: closeMenu, horizontalAlign: "end" }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={t("chat.moreActions")}
    data-app-floating-surface
    data-chat-message-menu
  >
    <div class="surface-floating-body flex flex-col">
      <button type="button" role="menuitem" class="menu-item" data-message-menu-action="edit" onclick={() => runMenuAction(own.onEdit)}>
        <Pencil />
        <span>{t("chat.organization.editMessage")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item menu-item-destructive" data-message-menu-action="delete" onclick={() => runMenuAction(own.onDelete)}>
        <Trash2 />
        <span>{t("chat.organization.deleteMessage")}</span>
      </button>
      {#if hasProvenance}
        <button type="button" role="menuitem" class="menu-item" data-message-menu-action="sent-from" onclick={() => runMenuAction(() => void toggleSentFrom())}>
          <MonitorSmartphone />
          <span>{t("chat.organization.sentFrom")}</span>
        </button>
      {/if}
    </div>
  </div>
{/if}

{#if provenance}
  <div
    use:portal
    use:anchoredPopover={{ anchor: moreButton, onOutside: closeSentFrom, horizontalAlign: "end" }}
    class="surface-floating surface-floating-body fixed z-90 w-floating-sm"
    role="dialog"
    aria-label={t("chat.organization.sentFrom")}
    data-app-floating-surface
  >
    {#if provenance.devices.length > 0}
      {@render deviceSection(t("chat.organization.sentFrom"), provenance.devices)}
    {/if}
    {#if provenance.lastEditedBy.length > 0}
      {@render deviceSection(t("chat.organization.lastEditedFrom"), provenance.lastEditedBy)}
    {/if}
  </div>
{/if}

<style>
  .message-action-controls { pointer-events:none; position:absolute; top:var(--chat-message-action-anchor-bottom,1.25rem); right:0; z-index:2; display:flex; align-items:center; overflow:hidden; opacity:0; transform:translateY(-100%); }
  .message-action-controls.grouped-message { top:0; transform:translateY(-50%); }
  .message-action-controls.visible,.message-action-controls:focus-within { pointer-events:auto; opacity:1; }
  .message-action-button { display:inline-grid; width:1.75rem; height:1.75rem; flex:0 0 auto; place-items:center; border-radius:0; color:var(--muted-foreground); }
  .message-action-button:focus-visible,.message-action-button.active,.message-action-button.copied { background:var(--accent); color:var(--foreground); }
  @media (hover:hover) { .message-action-button:hover:not(:disabled) { background:var(--accent); color:var(--foreground); } }
  .message-action-button:disabled { opacity:0.5; }
  .sent-from-device { padding:0.25rem 0.5rem; overflow-wrap:anywhere; }
</style>
