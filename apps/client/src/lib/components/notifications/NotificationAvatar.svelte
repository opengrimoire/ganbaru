<script lang="ts">
  import type { Component } from "svelte";
  import Bot from "@lucide/svelte/icons/bot";
  import Crown from "@lucide/svelte/icons/crown";
  import DatabaseBackup from "@lucide/svelte/icons/database-backup";
  import Download from "@lucide/svelte/icons/download";
  import FileText from "@lucide/svelte/icons/file-text";
  import GitCompare from "@lucide/svelte/icons/git-compare";
  import Mail from "@lucide/svelte/icons/mail";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import UserRoundCheck from "@lucide/svelte/icons/user-round-check";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import { getEventColor } from "$lib/calendar/utils";
  import type { EventColor } from "$lib/calendar/types";
  import ChatIconTile from "$lib/components/chat/identity/ChatIconTile.svelte";
  import ChatModelAvatar from "$lib/components/chat/identity/ChatModelAvatar.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { keyHue, personColor } from "$lib/components/sharing/person-color";
  import type {
    NotificationAgent,
    NotificationPerson,
    NotificationProject,
    NotificationSource,
  } from "$lib/notifications/model";
  import { getContacts } from "$lib/stores/contacts.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";

  /**
   * The picture at the start of a notification row: the person or Chat agent it is about with a small badge for the
   * project it happens in, or for its kind when no project is known, or a tile in the kind's own color when it is about
   * no one in particular.
   */
  let {
    source,
    person,
    agent = null,
    project = null,
    size,
  }: {
    source: NotificationSource;
    person: NotificationPerson | null;
    agent?: NotificationAgent | null;
    project?: NotificationProject | null;
    size: number;
  } = $props();

  type IconComponent = Component<{ size?: number; strokeWidth?: number; "aria-hidden"?: "true" }>;

  /** Each kind's icon and event palette slot, chosen so neighboring kinds do not share a color. */
  const SOURCE_LOOK: Record<NotificationSource, { icon: IconComponent; color: EventColor }> = {
    invitation: { icon: Mail, color: 17 },
    approval: { icon: UserRoundCheck, color: 12 },
    transfer: { icon: Crown, color: 8 },
    contactRequest: { icon: UserRoundPlus, color: 14 },
    assignment: { icon: Bot, color: 22 },
    agentModel: { icon: Bot, color: 5 },
    message: { icon: MessageSquare, color: 1 },
    note: { icon: FileText, color: 7 },
    conflict: { icon: GitCompare, color: 5 },
    authority: { icon: ShieldAlert, color: 3 },
    backup: { icon: DatabaseBackup, color: 31 },
    appUpdate: { icon: Download, color: 16 },
  };
  /** The badge's share of the avatar's side. */
  const BADGE_RATIO = 0.46;

  const theme = getTheme();
  const contacts = getContacts();
  const look = $derived(SOURCE_LOOK[source]);
  const tone = $derived(getEventColor(look.color, theme.current));
  const badgeSize = $derived(Math.round(size * BADGE_RATIO));
  const avatarColor = $derived.by((): EventColor => {
    if (person === null) return look.color;
    if (person.color !== null) return person.color;
    const key = person.key;
    const contactColor = key === null
      ? null
      : contacts.activeContacts.find((contact) => contact.publicKey === key)?.color ?? null;
    return personColor(contactColor, keyHue(key ?? person.name));
  });
</script>

{#snippet badge()}
  {#if project !== null}
    <span
      class="notification-badge project-badge"
      style:width={`${badgeSize}px`}
      style:height={`${badgeSize}px`}
    >
      <ProjectAvatar place={project} size={badgeSize} />
    </span>
  {:else}
    <span
      class="notification-badge"
      style:width={`${badgeSize}px`}
      style:height={`${badgeSize}px`}
      style:background={tone.bg}
      style:color={tone.text}
    >
      <look.icon size={Math.round(badgeSize * 0.62)} strokeWidth={2.5} aria-hidden="true" />
    </span>
  {/if}
{/snippet}

{#if agent !== null && agent.iconFamilyId !== null}
  <span class="notification-avatar" style:width={`${size}px`} style:height={`${size}px`}>
    <ChatModelAvatar familyId={agent.iconFamilyId} label={agent.name} {size} />
    {@render badge()}
  </span>
{:else if person !== null}
  <span class="notification-avatar" style:width={`${size}px`} style:height={`${size}px`}>
    <PersonAvatar displayName={person.name} color={avatarColor} {size} />
    {@render badge()}
  </span>
{:else}
  <ChatIconTile {size} background={tone.bg} color={tone.text}>
    <look.icon size={Math.round(size * 0.5)} aria-hidden="true" />
  </ChatIconTile>
{/if}

<style>
  .notification-avatar {
    position: relative;
    display: inline-grid;
    flex: 0 0 auto;
  }

  /* The ring takes the color of the surface behind the row, so the badge reads as cut out of the avatar. */
  .notification-badge {
    position: absolute;
    right: -3px;
    bottom: -3px;
    display: grid;
    place-items: center;
    border-radius: 9999px;
    box-shadow: 0 0 0 2px var(--notification-badge-ring, var(--popover));
  }

  /* A project keeps the rounded square of its own avatar. */
  .project-badge {
    overflow: hidden;
    border-radius: var(--chat-participant-avatar-radius, 22%);
  }
</style>
