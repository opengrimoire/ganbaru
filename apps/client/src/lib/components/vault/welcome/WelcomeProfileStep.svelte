<script lang="ts">
  import AtSign from "@lucide/svelte/icons/at-sign";
  import { profileImageAssetUrl } from "$lib/api/profile-image";
  import ProfileAvatar from "$lib/components/profile/ProfileAvatar.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import PictureCropDialog from "$lib/components/ui/PictureCropDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { createProfileEditor } from "$lib/profile/profile-editor.svelte";
  import {
    PROFILE_DISPLAY_NAME_FALLBACK,
    PROFILE_DISPLAY_NAME_MAX_CHARS,
    PROFILE_FULL_NAME_MAX_CHARS,
  } from "$lib/stores/preference-options";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";
  import { WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS } from "$lib/vault/welcome-layout";
  import WelcomePictureFields from "./WelcomePictureFields.svelte";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen where the person says who they are: a display name, an optional full name, and a picture. The
   * picture is an image, or their initials on a color; the color stays selectable beside an image, for when it is
   * removed. It edits the same profile as Settings, so it opens with whatever is already saved, and everything saves as
   * it changes. Only the display name is required: `canContinue` stays false until it is filled. Enter moves from one
   * name to the next and then on.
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
  const fieldId = $props.id();
  const AVATAR_SIZE = 72;

  let displayNameInput = $state<HTMLInputElement | null>(null);
  let fullNameInput = $state<HTMLInputElement | null>(null);
  let pictureButton = $state<HTMLButtonElement | null>(null);

  const profile = createProfileEditor({
    onDisplayNameSaved: () => onDisplayNameSaved?.() ?? Promise.resolve(),
    onCropClosed: () => pictureButton?.focus({ preventScroll: true }),
  });

  const namesReady = $derived(profile.hasDisplayName && profile.validationMessage === null);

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
      <WelcomeStepHeader headline={t("vaultSetup.profile.headline")} />

      <div class="grid gap-6 @min-[760px]:grid-cols-2 @min-[760px]:gap-12">
        <div class="flex min-w-0 flex-col gap-4 @min-[760px]:gap-5">
          <label class="flex flex-col gap-2">
            <span class="text-sm font-medium text-foreground">
              {t("settings.profileIdentity.displayName")}<span class="ml-0.5 text-destructive" aria-hidden="true">*</span>
            </span>
            <span class="field flex min-h-11 w-full min-w-0 items-center gap-1.5 pr-0 pl-3">
              <AtSign size={16} strokeWidth={1.9} class="shrink-0 text-muted-foreground" aria-hidden="true" />
              <input
                bind:this={displayNameInput}
                class="field-bare min-w-0 flex-1 self-stretch pr-3 text-base text-foreground"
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
            </span>
          </label>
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
          <WelcomePictureFields
            bind:uploadButton={pictureButton}
            hasImage={profile.shownImagePath !== null}
            icon={profile.shownIcon}
            color={profile.color}
            busy={profile.savingImage}
            onUpload={() => void profile.chooseImage()}
            onAdjust={profile.adjustImage}
            onRemove={profile.removeImage}
            onIconChange={(icon) => profile.setIcon(icon, true)}
            onIconRemove={profile.removeIcon}
            onColorChange={(slot) => (profile.color = slot)}
          >
            {#snippet avatar()}
              <ProfileAvatar
                displayName={profile.displayName || PROFILE_DISPLAY_NAME_FALLBACK}
                imagePath={profile.shownImagePath}
                crop={profile.imageCrop}
                icon={profile.shownIcon}
                color={profile.color}
                size={AVATAR_SIZE}
              />
            {/snippet}
          </WelcomePictureFields>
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
    <PictureCropDialog
      imagePath={editor.image.path}
      loadImageUrl={profileImageAssetUrl}
      initialCrop={editor.crop}
      onApply={profile.applyCrop}
      onCancel={profile.cancelCrop}
    />
  {/key}
{/if}
