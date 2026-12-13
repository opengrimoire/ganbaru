<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pencil from "@lucide/svelte/icons/pencil";
  import { profileImageAssetUrl } from "$lib/api/profile-image";
  import ContactCodeSettings from "$lib/components/settings/contacts/ContactCodeSettings.svelte";
  import ProfileAvatar from "$lib/components/profile/ProfileAvatar.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import PictureCropDialog from "$lib/components/ui/PictureCropDialog.svelte";
  import PicturePanel from "$lib/components/ui/PicturePanel.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { createProfileEditor } from "$lib/profile/profile-editor.svelte";
  import {
    PROFILE_DISPLAY_NAME_FALLBACK,
    PROFILE_DISPLAY_NAME_MAX_CHARS,
    PROFILE_FULL_NAME_MAX_CHARS,
  } from "$lib/stores/preference-options";
  import { getNotes } from "$lib/stores/notes.svelte";
  import { cn } from "$lib/utils";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";

  /** Settings > Profile: names and picture save as soon as they change, followed by the contact code settings. */
  let {
    notificationsAvailable = true,
  }: {
    /** Whether this platform shows invitation notifications, so their settings appear. */
    notificationsAvailable?: boolean;
  } = $props();

  const notes = getNotes();
  const { t } = getLocalization();
  const PROFILE_AVATAR_SIZE = 40;

  let avatarTrigger = $state<HTMLButtonElement | undefined>();
  let avatarPanelOpen = $state(false);

  const profile = createProfileEditor({
    onDisplayNameSaved: () => notes.refreshLocalAuthor(),
    onCropOpened: () => (avatarPanelOpen = false),
    onCropClosed: () => avatarTrigger?.focus({ preventScroll: true }),
  });

  function handleIdentityKeydown(event: KeyboardEvent): void {
    if (event.key === "Enter") {
      event.preventDefault();
      void profile.saveNames();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      profile.revertNames();
    }
  }
</script>

<div class="flex min-h-full flex-col">
  <div class="flex flex-1 flex-col gap-6 pb-6">
    <section class="flex flex-col gap-4">
      <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.profileIdentity.heading")}</h2>

      <div class="flex flex-col gap-3">
        <div class="flex items-center justify-between gap-4 px-1 py-1 max-[480px]:flex-col max-[480px]:items-stretch max-[480px]:gap-2">
          <div class="min-w-0 flex-1">
            <label for="profile-display-name" class="text-[0.866667rem] text-foreground">
              {t("settings.profileIdentity.displayName")}
            </label>
            <div class="mt-0.5 text-[0.8rem] text-muted-foreground">
              {t("settings.profileIdentity.description")}
            </div>
          </div>

          <input
            id="profile-display-name"
            class="field w-44 min-w-0 px-2.5 text-left text-[0.8rem] font-medium text-foreground max-[480px]:w-full"
            bind:value={profile.displayName}
            maxlength={PROFILE_DISPLAY_NAME_MAX_CHARS}
            onchange={() => void profile.saveNames()}
            onpointerdown={moveTextInputCaretToPointer}
            onkeydown={handleIdentityKeydown}
          />
        </div>
        <div class="flex items-center justify-between gap-4 px-1 py-1 max-[480px]:flex-col max-[480px]:items-stretch max-[480px]:gap-2">
          <div class="min-w-0 flex-1">
            <label for="profile-full-name" class="text-[0.866667rem] text-foreground">
              {t("settings.profileIdentity.fullName")}
            </label>
            <div class="mt-0.5 text-[0.8rem] text-muted-foreground">
              {t("settings.profileIdentity.fullNameDescription")}
            </div>
          </div>

          <input
            id="profile-full-name"
            class="field w-44 min-w-0 px-2.5 text-left text-[0.8rem] font-medium text-foreground max-[480px]:w-full"
            bind:value={profile.fullName}
            maxlength={PROFILE_FULL_NAME_MAX_CHARS}
            onchange={() => void profile.saveNames()}
            onpointerdown={moveTextInputCaretToPointer}
            onkeydown={handleIdentityKeydown}
          />
        </div>
        <div class="flex items-center justify-between gap-4 px-1 py-1">
          <div class="min-w-0 flex-1">
            <div class="text-[0.866667rem] text-foreground">{t("settings.profileIdentity.picture")}</div>
            <div class="mt-0.5 text-[0.8rem] text-muted-foreground">
              {t("settings.profileIdentity.pictureDescription")}
            </div>
          </div>
          <button
            bind:this={avatarTrigger}
            type="button"
            class="group relative flex shrink-0 rounded-lg focus:outline-none focus-visible:ring-1 focus-visible:ring-ring"
            aria-label={t("settings.profileIdentity.editPicture")}
            aria-haspopup="dialog"
            aria-expanded={avatarPanelOpen}
            data-app-tooltip-disabled="true"
            onclick={() => (avatarPanelOpen = !avatarPanelOpen)}
          >
            <ProfileAvatar
              displayName={profile.displayName || PROFILE_DISPLAY_NAME_FALLBACK}
              imagePath={profile.shownImagePath}
              crop={profile.imageCrop}
              icon={profile.shownIcon}
              color={profile.color}
              size={PROFILE_AVATAR_SIZE}
            />
            <span
              class={cn(
                "absolute -right-1 -bottom-1 flex size-5 items-center justify-center rounded-full border border-border bg-card text-foreground transition-colors group-hover:bg-accent group-active:bg-accent",
                avatarPanelOpen && "bg-accent",
              )}
              aria-hidden="true"
            >
              {#if profile.savingImage}
                <LoaderCircle size={11} strokeWidth={2} class="animate-spin motion-reduce:animate-none" />
              {:else}
                <Pencil size={10} strokeWidth={2} />
              {/if}
            </span>
          </button>
        </div>
        {#if avatarPanelOpen && avatarTrigger}
          <PicturePanel
            anchor={avatarTrigger}
            label={t("settings.profileIdentity.editPicture")}
            hasImage={profile.hasImage}
            useImage={profile.useImage}
            icon={profile.icon}
            useIcon={profile.shownIcon !== null}
            color={profile.color}
            busy={profile.savingImage}
            onUpload={() => void profile.chooseImage()}
            onAdjust={profile.adjustImage}
            onRemove={profile.removeImage}
            onUseImageChange={(useImage) => (profile.useImage = useImage)}
            onIconChange={profile.setIcon}
            onColorChange={(color) => (profile.color = color)}
            onClose={() => (avatarPanelOpen = false)}
          />
        {/if}
        {#if profile.cropEditor}
          {@const editor = profile.cropEditor}
          {#key editor.image.path}
            <PictureCropDialog
              imagePath={editor.image.path}
              loadImageUrl={profileImageAssetUrl}
              initialCrop={editor.crop}
              onApply={profile.applyCrop}
              onCancel={profile.cancelCrop}
            />
          {/key}
        {/if}
      </div>

      {#if profile.saveError}
        <div class="px-1 text-[0.8rem] leading-5">
          <Notice message={profile.saveError} />
        </div>
      {:else if profile.validationMessage}
        <span role="alert" class="px-1 text-[0.8rem] leading-5 text-destructive">
          {profile.validationMessage}
        </span>
      {/if}
    </section>

    <ContactCodeSettings {notificationsAvailable} />
  </div>
</div>
