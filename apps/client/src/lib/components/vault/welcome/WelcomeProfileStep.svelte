<script lang="ts">
  import Crop from "@lucide/svelte/icons/crop";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Trash2 from "@lucide/svelte/icons/trash";
  import ProfileAvatar from "$lib/components/profile/ProfileAvatar.svelte";
  import ProfileImageCropDialog from "$lib/components/profile/ProfileImageCropDialog.svelte";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { createProfileEditor } from "$lib/profile/profile-editor.svelte";
  import {
    PROFILE_DISPLAY_NAME_FALLBACK,
    PROFILE_DISPLAY_NAME_MAX_CHARS,
    PROFILE_FULL_NAME_MAX_CHARS,
  } from "$lib/stores/preference-options";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";
  import {
    ONBOARDING_SECONDARY_BUTTON_CLASS,
    WELCOME_COLUMN_CLASS,
    WELCOME_TOP_PADDING_CLASS,
  } from "$lib/vault/welcome-layout";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen where the person says who they are: a display name, an optional full name, and a picture: an
   * image, or their initials on a color, which stays selectable for when there is no image. It edits the same profile as Settings, so it opens with whatever
   * is already saved, and everything saves as it changes. Only the display name is required: `canContinue` stays false
   * until it is filled. Enter moves from one name to the next and then on.
   */
  let {
    canContinue = $bindable(false),
    onContinue,
    onDisplayNameSaved,
  }: {
    /** Whether the names as typed let the person move on. */
    canContinue?: boolean;
    /** Moves to the next screen, for Enter on the last name. */
    onContinue: () => void;
    /** Runs once a new display name is saved, where Notes may already hold the previous one. */
    onDisplayNameSaved?: () => Promise<unknown>;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();
  const fieldId = $props.id();
  const AVATAR_SIZE = 72;
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const PICTURE_ICON_BUTTON_CLASS =
    "inline-flex size-11 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground active:bg-accent disabled:cursor-not-allowed disabled:opacity-60";

  let displayNameInput = $state<HTMLInputElement | null>(null);
  let fullNameInput = $state<HTMLInputElement | null>(null);
  let pictureButton = $state<HTMLButtonElement | null>(null);

  const profile = createProfileEditor({
    onDisplayNameSaved: () => onDisplayNameSaved?.() ?? Promise.resolve(),
    onCropClosed: () => pictureButton?.focus({ preventScroll: true }),
  });

  const namesReady = $derived(profile.hasDisplayName && profile.validationMessage === null);

  /** The main picture button; a saved image turned off in Settings comes back instead of being picked again. */
  const pictureAction = $derived.by(() => {
    if (profile.shownImagePath) {
      return { label: t("settings.profileIdentity.replacePicture"), run: () => void profile.chooseImage() };
    }
    if (profile.hasImage) {
      return { label: t("settings.profileIdentity.useImage"), run: () => (profile.useImage = true) };
    }
    return { label: t("settings.profileIdentity.uploadPicture"), run: () => void profile.chooseImage() };
  });

  $effect.pre(() => {
    canContinue = namesReady;
  });

  function continueFromFullName(): void {
    if (namesReady) onContinue();
    else displayNameInput?.focus();
  }

  function handleNameKeydown(event: KeyboardEvent, advance: () => void): void {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    void profile.saveNames();
    if (profile.validationMessage === null) advance();
  }
</script>

<section class="relative flex h-full flex-col">
  <div use:scrollEdgeFadeAction={{ edges: "bottom" }} class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
    <div class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-6 pb-4 @min-[860px]:gap-10 @min-[860px]:pb-6")}>
      <WelcomeStepHeader headline={t("vaultSetup.profile.headline")} body={t("vaultSetup.profile.body")} />

      <div class="grid gap-6 @min-[760px]:grid-cols-2 @min-[760px]:gap-12">
        <div class="flex min-w-0 flex-col gap-4 @min-[760px]:gap-5">
          <div class="flex flex-col gap-2">
            <label for="{fieldId}-display-name" class="text-sm font-medium text-foreground">
              {t("settings.profileIdentity.displayName")}<span class="ml-0.5 text-destructive" aria-hidden="true">*</span>
            </label>
            <input
              bind:this={displayNameInput}
              id="{fieldId}-display-name"
              class="field min-h-11 w-full min-w-0 px-3 text-base text-foreground"
              bind:value={profile.displayName}
              maxlength={PROFILE_DISPLAY_NAME_MAX_CHARS}
              autocomplete="off"
              autocapitalize="words"
              spellcheck="false"
              enterkeyhint="next"
              aria-required="true"
              onchange={() => void profile.saveNames()}
              onpointerdown={moveTextInputCaretToPointer}
              onkeydown={(event) => handleNameKeydown(event, () => fullNameInput?.focus())}
            />
          </div>
          <div class="flex flex-col gap-2">
            <label for="{fieldId}-full-name" class="text-sm font-medium text-foreground">
              {t("settings.profileIdentity.fullName")}
            </label>
            <input
              bind:this={fullNameInput}
              id="{fieldId}-full-name"
              class="field min-h-11 w-full min-w-0 px-3 text-base text-foreground"
              bind:value={profile.fullName}
              maxlength={PROFILE_FULL_NAME_MAX_CHARS}
              autocomplete="off"
              autocapitalize="words"
              spellcheck="false"
              enterkeyhint="next"
              onchange={() => void profile.saveNames()}
              onpointerdown={moveTextInputCaretToPointer}
              onkeydown={(event) => handleNameKeydown(event, continueFromFullName)}
            />
          </div>
          {#if profile.validationMessage}
            <p role="alert" class="text-sm text-destructive">{profile.validationMessage}</p>
          {/if}
        </div>

        <div role="group" aria-labelledby="{fieldId}-picture" class="flex min-w-0 flex-col gap-3 @min-[760px]:gap-4">
          <h2 id="{fieldId}-picture" class="text-sm font-medium text-foreground">{t("settings.profileIdentity.picture")}</h2>
          <div class="flex min-w-0 items-center gap-4">
            <ProfileAvatar
              displayName={profile.displayName || PROFILE_DISPLAY_NAME_FALLBACK}
              imagePath={profile.shownImagePath}
              crop={profile.imageCrop}
              color={profile.color}
              size={AVATAR_SIZE}
            />
            <div class="flex min-w-0 items-center gap-1">
              <button
                bind:this={pictureButton}
                type="button"
                class={ONBOARDING_SECONDARY_BUTTON_CLASS}
                disabled={profile.savingImage}
                onclick={pictureAction.run}
              >
                {#if profile.savingImage}
                  <LoaderCircle size={16} strokeWidth={2} class="shrink-0 animate-spin motion-reduce:animate-none" aria-hidden="true" />
                {:else}
                  <ImagePlus size={16} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
                {/if}
                <span class="truncate">{pictureAction.label}</span>
              </button>
              {#if profile.shownImagePath}
                <button
                  type="button"
                  class={PICTURE_ICON_BUTTON_CLASS}
                  aria-label={t("settings.profileIdentity.adjustPicture")}
                  disabled={profile.savingImage}
                  onclick={profile.adjustImage}
                >
                  <Crop size={18} strokeWidth={1.75} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  class={PICTURE_ICON_BUTTON_CLASS}
                  aria-label={t("settings.profileIdentity.removePicture")}
                  disabled={profile.savingImage}
                  onclick={profile.removeImage}
                >
                  <Trash2 size={18} strokeWidth={1.75} aria-hidden="true" />
                </button>
              {/if}
            </div>
          </div>
          <ColorSwatchGrid
            selected={profile.color}
            theme={theme.current}
            label={t("settings.profileIdentity.colorHeading")}
            swatchLabel={(_slot, index) => t("settings.profileIdentity.selectColor", index + 1)}
            touch
            fill={touch}
            class="mx-0"
            onSelect={(slot) => (profile.color = slot)}
          />
          {#if profile.saveError}
            <Notice message={profile.saveError} />
          {/if}
        </div>
      </div>
    </div>
  </div>
</section>

{#if profile.cropEditor}
  {@const editor = profile.cropEditor}
  {#key editor.image.path}
    <ProfileImageCropDialog
      imagePath={editor.image.path}
      initialCrop={editor.crop}
      onApply={profile.applyCrop}
      onCancel={profile.cancelCrop}
    />
  {/key}
{/if}
