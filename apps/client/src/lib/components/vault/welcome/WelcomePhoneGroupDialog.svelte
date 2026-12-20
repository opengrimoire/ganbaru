<script lang="ts">
  import WelcomeCaret from "$lib/components/vault/welcome/WelcomeCaret.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { CHAT_GROUP_DONE_TARGET } from "$lib/vault/welcome-chat-tabs";
  import { filmPressTransform } from "$lib/vault/welcome-film";
  import { WORKSPACE_TAB_GROUP_COLORS } from "$lib/workspace-tabs/model";

  /** The phone's dialog that names a new tab group and picks its color, over a dimmed welcome scene. */
  let {
    name,
    caretOn,
    press,
  }: {
    name: string;
    /** Whether the name field shows its caret. */
    caretOn: boolean;
    /** How far Done is pressed, from 0 to 1. */
    press: number;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();
</script>

<div data-scene-cover class="absolute inset-0 z-50 flex items-center justify-center p-4">
  <div class="surface-backdrop absolute inset-0"></div>
  <div class="surface-dialog relative flex w-full max-w-sm flex-col gap-5 p-5">
    <span class="text-lg font-medium">{t("mobile.tabs.newTabGroup")}</span>
    <span class="field flex h-11 w-full items-center text-base"><span class="min-w-0 truncate">{name}</span>{#if caretOn}<WelcomeCaret />{/if}</span>
    <div class="contents" inert>
      <ColorSwatchGrid
        selected={WORKSPACE_TAB_GROUP_COLORS[0]}
        theme={theme.current}
        label={t("titleBar.group.color")}
        swatchLabel={(_color, index) => `${t("titleBar.group.color")} ${index + 1}`}
        touch
        fill
        onSelect={() => {}}
      />
    </div>
    <span
      data-cursor={CHAT_GROUP_DONE_TARGET}
      class="flex h-11 items-center self-end rounded-full bg-primary px-6 text-sm font-medium text-primary-foreground"
      style:transform={press > 0 ? filmPressTransform(press) : undefined}
    >{t("common.done")}</span>
  </div>
</div>
