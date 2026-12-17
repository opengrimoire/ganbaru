<!--
  @component
  The Share button of a project header, with the avatar stack of the other people who have access. It opens the
  project settings at the members, which hold every sharing change, and hides where this device can't share the
  project; a failed read leaves the failure to the members section.
-->
<script lang="ts">
  import Share2 from "@lucide/svelte/icons/share-2";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { shareEntryView } from "$lib/components/sharing/access-read";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";

  let {
    projectId,
    open,
    avatars = true,
    buttonClass,
    iconSize = 14,
    iconStrokeWidth = 1.75,
    onOpen,
  }: {
    projectId: string;
    /** Whether the project settings are open at the members. */
    open: boolean;
    /** Whether the avatar stack shows; phone top bars leave it out for room. */
    avatars?: boolean;
    /** The surrounding toolbar's button class, given whether the members are open. */
    buttonClass: (open: boolean) => string;
    iconSize?: number;
    iconStrokeWidth?: number;
    onOpen: () => void;
  } = $props();

  const AVATAR_SIZE = 20;
  const localization = getLocalization();
  const { t } = localization;
  const people = getProjectPeople();

  $effect(() => { people.ensure(projectId); });

  const view = $derived(shareEntryView(people.read(projectId)));
</script>

{#if view.showButton}
  {#if avatars && view.people.length > 0}
    <ul class="flex shrink-0 items-center -space-x-1.5 px-0.5" aria-label={t("collaboration.indicators.peopleWithAccess")} data-share-avatars>
      {#each view.people as person (person.personKey)}
        {@const name = person.name ?? t("collaboration.share.unknownPerson")}
        <li class="rounded-full ring-2 ring-background" title={name}>
          <SharePersonAvatar personKey={person.personKey} {name} hue={person.hue} size={AVATAR_SIZE} />
          <span class="sr-only">{name}</span>
        </li>
      {/each}
      {#if view.morePeople > 0}
        <li class="relative grid h-5 min-w-5 place-items-center rounded-full bg-muted px-1 text-[0.666667rem] text-muted-foreground ring-2 ring-background">
          {t("collaboration.indicators.morePeople", formatNumber(localization.locale, view.morePeople))}
        </li>
      {/if}
    </ul>
  {/if}
  <button
    type="button"
    class={buttonClass(open)}
    aria-label={t("collaboration.share.title")}
    data-app-tooltip={t("collaboration.share.title")}
    aria-haspopup="dialog"
    aria-expanded={open}
    data-project-toolbar-trigger="members"
    onclick={onOpen}
  >
    <Share2 size={iconSize} strokeWidth={iconStrokeWidth} />
  </button>
{/if}
