<!--
  @component
  The credits of the sound effects or the icons, one Settings row each: where the app uses the work, then the work, its
  author, and its license.
-->
<script lang="ts">
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import SettingsActionRow from "../SettingsActionRow.svelte";
  import AboutLink from "./AboutLink.svelte";

  let { kind }: { kind: "sounds" | "icons" } = $props();

  interface Credit {
    appUse: () => string;
    /** The file the app plays, for works the repository keeps as one file each. */
    filename?: string;
    source: string;
    sourceUrl: string;
    author: () => string;
    authorUrl: string;
    license: () => string;
  }

  const SOUND_FILE_BASE_URL = "https://github.com/opengrimoire/ganbaru/blob/main/apps/client/static/sfx/";
  const { t } = getLocalization();

  const soundCredits: readonly Credit[] = [
    {
      appUse: () => t("settings.about.soundUse.eventNotification"),
      filename: "event-notification.wav",
      source: "Short Success Sound Glockenspiel Treasure Video Game.mp3",
      sourceUrl: "https://freesound.org/people/FunWithSound/sounds/456965/",
      author: () => "FunWithSound",
      authorUrl: "https://freesound.org/people/FunWithSound/",
      license: () => "Creative Commons 0",
    },
    {
      appUse: () => t("settings.about.soundUse.idleAlert"),
      filename: "idle-alert.wav",
      source: "Soft Short App Melody",
      sourceUrl: "https://freesound.org/people/CogFireStudios/sounds/619837/",
      author: () => "CogFireStudios",
      authorUrl: "https://freesound.org/people/CogFireStudios/",
      license: () => "Creative Commons 0",
    },
    {
      appUse: () => t("settings.about.soundUse.focusFailureAfterLongIdle"),
      filename: "focus-session-failed-long-idle.wav",
      source: "Game Over 8 (One wrong step) .aif",
      sourceUrl: "https://freesound.org/people/SilverIllusionist/sounds/562103/",
      author: () => "SilverIllusionist",
      authorUrl: "https://freesound.org/people/SilverIllusionist/",
      license: () => "Attribution 4.0",
    },
    {
      appUse: () => t("settings.about.soundUse.oneMinuteBeforeBreak"),
      filename: "focus-ending-warning.wav",
      source: "sfx_rpg_ui_focus",
      sourceUrl: "https://freesound.org/people/MATUSTRM/sounds/848972/",
      author: () => "MATUSTRM",
      authorUrl: "https://freesound.org/people/MATUSTRM/",
      license: () => "Creative Commons 0",
    },
    {
      appUse: () => t("settings.about.soundUse.breakStart"),
      filename: "break-start.wav",
      source: "Success 03",
      sourceUrl: "https://freesound.org/people/rhodesmas/sounds/322930/",
      author: () => "rhodesmas",
      authorUrl: "https://freesound.org/people/rhodesmas/",
      license: () => "Attribution 4.0",
    },
    {
      appUse: () => t("settings.about.soundUse.breakFinish"),
      filename: "break-finished.wav",
      source: "Achievement Happy Beeps Jingle",
      sourceUrl: "https://freesound.org/people/CogFireStudios/sounds/619838/",
      author: () => "CogFireStudios",
      authorUrl: "https://freesound.org/people/CogFireStudios/",
      license: () => "Attribution 4.0",
    },
    {
      appUse: () => t("settings.about.soundUse.eventFinish"),
      filename: "event-finished.wav",
      source: "Reflective Guitar Chords #1",
      sourceUrl: "https://freesound.org/people/SilverIllusionist/sounds/843310/",
      author: () => "SilverIllusionist",
      authorUrl: "https://freesound.org/people/SilverIllusionist/",
      license: () => "Creative Commons 0",
    },
    {
      appUse: () => t("settings.about.soundUse.dayCompleted"),
      filename: "pomodoro-day-complete.wav",
      source: "Victory Fanfare (Light Wills Ever) no drums",
      sourceUrl: "https://freesound.org/people/SilverIllusionist/sounds/669323/",
      author: () => "SilverIllusionist",
      authorUrl: "https://freesound.org/people/SilverIllusionist/",
      license: () => "Creative Commons 0",
    },
    {
      appUse: () => t("settings.about.soundUse.workweekCompleted"),
      filename: "pomodoro-workweek-complete.wav",
      source: "Victory Fanfare (RPG or High Fantasy)",
      sourceUrl: "https://freesound.org/people/SilverIllusionist/sounds/659751/",
      author: () => "SilverIllusionist",
      authorUrl: "https://freesound.org/people/SilverIllusionist/",
      license: () => "Attribution 4.0",
    },
    {
      appUse: () => t("settings.about.soundUse.aiResponseFinished"),
      filename: "ai-response-finished.wav",
      source: "Three-Note Doorbell or Notification",
      sourceUrl: "https://freesound.org/people/eqylizer/sounds/624599/",
      author: () => "eqylizer",
      authorUrl: "https://freesound.org/people/eqylizer/",
      license: () => "Creative Commons 0",
    },
  ];

  const iconCredits: readonly Credit[] = [
    {
      appUse: () => t("settings.about.iconUse.interface"),
      source: "Lucide",
      sourceUrl: "https://github.com/lucide-icons/lucide",
      author: () => t("settings.about.lucideAuthor"),
      authorUrl: "https://github.com/lucide-icons/lucide/graphs/contributors",
      license: () => t("settings.about.lucideLicense"),
    },
    {
      appUse: () => t("settings.about.iconUse.chatFiles"),
      source: "vscode-icons",
      sourceUrl: "https://github.com/vscode-icons/vscode-icons",
      author: () => t("settings.about.vscodeIconsAuthor"),
      authorUrl: "https://github.com/vscode-icons/vscode-icons/graphs/contributors",
      license: () => t("settings.about.vscodeIconsLicense"),
    },
  ];

  const credits = $derived(kind === "sounds" ? soundCredits : iconCredits);

  function soundFileUrl(filename: string): string {
    return `${SOUND_FILE_BASE_URL}${encodeURIComponent(filename)}`;
  }
</script>

<div class="flex min-w-0 flex-col gap-3">
  {#each credits as credit (credit.sourceUrl)}
    {#snippet description()}
      <div>
        <AboutLink url={credit.sourceUrl} label={credit.source} />
        {t("settings.about.creditBy")}
        <AboutLink url={credit.authorUrl} label={credit.author()} />
      </div>
      <div>{t("settings.about.licenseHeading")}: {credit.license()}</div>
      {#if credit.filename}
        <div>{t("settings.about.file")}: <AboutLink url={soundFileUrl(credit.filename)} label={credit.filename} /></div>
      {/if}
    {/snippet}
    <SettingsActionRow label={credit.appUse()} {description} />
  {/each}
</div>
