<!--
  @component
  The configuration section above the shortcut list. It turns the system shortcut that dictates in any app on and off,
  and records another one. On a desktop that manages its own shortcuts it shows the command to use there. The section
  is absent where no text of other apps can be written.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { readDictationShortcut, setDictationShortcut } from "$lib/api/dictation-shortcut";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import {
    SUGGESTED_DICTATION_SHORTCUT,
    isSuperKey,
    systemShortcutKeys,
    systemShortcutOf,
    type SystemShortcut,
    type SystemShortcutSetup,
  } from "$lib/dictation/system-shortcut";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM } from "$lib/platform";
  import { activateModalKeyboardLayer } from "$lib/modal-focus";
  import ShortcutKeys from "./ShortcutKeys.svelte";

  type Reading = { kind: "reading" } | { kind: "failed" } | { kind: "read"; setup: SystemShortcutSetup };
  type Edit =
    | { kind: "none" }
    | { kind: "recording" }
    | { kind: "saving" }
    | { kind: "taken"; shortcut: SystemShortcut }
    | { kind: "failed" };

  const { t } = getLocalization();
  let reading = $state.raw<Reading>({ kind: "reading" });
  let edit = $state.raw<Edit>({ kind: "none" });
  /** The shortcut the switch turns on. */
  let offered = $state.raw<SystemShortcut>(SUGGESTED_DICTATION_SHORTCUT);

  const current = $derived(reading.kind === "read" && reading.setup.kind === "managed" ? reading.setup.shortcut : null);
  const keys = $derived(keysOf(current ?? offered));

  function keysOf(shortcut: SystemShortcut): string[] {
    return systemShortcutKeys(shortcut, t("dictationShortcut.space"), BUILD_PLATFORM === "windows" ? "Win" : "Super");
  }

  async function read(): Promise<void> {
    reading = { kind: "reading" };
    try {
      const setup = await readDictationShortcut();
      if (setup.kind === "managed" && setup.shortcut !== null) offered = setup.shortcut;
      reading = { kind: "read", setup };
    } catch (error: unknown) {
      console.warn("the dictation shortcut could not be read", error);
      reading = { kind: "failed" };
    }
  }

  async function save(shortcut: SystemShortcut | null): Promise<void> {
    if (edit.kind === "saving") return;
    edit = { kind: "saving" };
    try {
      if (await setDictationShortcut(shortcut) === "taken" && shortcut !== null) {
        edit = { kind: "taken", shortcut };
        return;
      }
      if (shortcut !== null) offered = shortcut;
      reading = { kind: "read", setup: { kind: "managed", shortcut } };
      edit = { kind: "none" };
    } catch (error: unknown) {
      console.warn("the dictation shortcut could not be saved", error);
      edit = { kind: "failed" };
    }
  }

  function stopRecording(): void {
    if (edit.kind === "recording") edit = { kind: "none" };
  }

  /** Reads the next key press of the whole window as the shortcut. Escape and a click elsewhere leave it as it was. */
  function record(): (() => void) | void {
    if (edit.kind !== "recording") return;
    let superHeld = false;
    const release = (event: KeyboardEvent): void => {
      if (isSuperKey(event)) superHeld = false;
    };
    const removeLayer = activateModalKeyboardLayer((event) => {
      event.preventDefault();
      if (isSuperKey(event)) superHeld = true;
      if (event.key === "Escape") {
        stopRecording();
        return;
      }
      const shortcut = systemShortcutOf(event, superHeld);
      if (shortcut !== null) void save(shortcut);
    });
    window.addEventListener("keyup", release, true);
    return () => {
      window.removeEventListener("keyup", release, true);
      removeLayer();
    };
  }

  $effect(record);

  onMount(() => { void read(); });
</script>

{#snippet text(description: string)}
  <div class="min-w-0 flex-1">
    <div class="text-[0.866667rem] text-foreground">{t("dictationShortcut.label")}</div>
    <div class="mt-0.5 text-[0.8rem] text-muted-foreground">{description}</div>
  </div>
{/snippet}

{#if reading.kind === "failed" || (reading.kind === "read" && reading.setup.kind !== "unavailable")}
  <section class="flex shrink-0 flex-col gap-4">
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("dictationShortcut.configurationHeading")}</h2>
    {#if reading.kind === "failed"}
      <div class="flex items-center justify-between gap-4 px-1 py-1" role="alert">
        {@render text(t("dictationShortcut.readFailed"))}
        <button type="button" class="rounded-md px-2.5 py-1 text-[0.8rem] text-foreground transition-colors hover:bg-accent" onclick={() => void read()}>
          {t("common.retry")}
        </button>
      </div>
    {:else if reading.kind === "read" && reading.setup.kind === "manual"}
      <div class="flex flex-col gap-2 px-1 py-1">
        {@render text(t("dictationShortcut.manualDescription"))}
        <CommandBox command={reading.setup.command} />
      </div>
    {:else if reading.kind === "read" && reading.setup.kind === "managed"}
      <div class="flex flex-col gap-1 px-1 py-1">
        <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
          {@render text(t("dictationShortcut.description"))}
          <div class="flex shrink-0 items-center gap-3">
            <button
              type="button"
              class={["flex min-h-8 items-center rounded-md px-1.5 transition-colors hover:bg-accent disabled:opacity-45", current === null && edit.kind !== "recording" && "opacity-60 hover:opacity-100"]}
              aria-label={edit.kind === "recording" ? t("dictationShortcut.recording") : t("dictationShortcut.change", keys.join(" + "))}
              disabled={edit.kind === "saving"}
              onclick={() => { edit = edit.kind === "recording" ? { kind: "none" } : { kind: "recording" }; }}
              onblur={stopRecording}
            >
              {#if edit.kind === "recording"}
                <span class="px-1 text-[0.8rem] text-primary">{t("dictationShortcut.recording")}</span>
              {:else}
                <ShortcutKeys {keys} />
              {/if}
            </button>
            <Switch
              checked={current !== null}
              disabled={edit.kind === "saving"}
              ariaLabel={t("dictationShortcut.label")}
              onChange={(on) => void save(on ? offered : null)}
            />
          </div>
        </div>
        {#if edit.kind === "taken" || edit.kind === "failed"}
          <div class="text-[0.8rem] text-destructive" role="alert">
            {edit.kind === "taken" ? t("dictationShortcut.taken", keysOf(edit.shortcut).join(" + ")) : t("dictationShortcut.saveFailed")}
          </div>
        {/if}
      </div>
    {/if}
  </section>
  <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>
{/if}
