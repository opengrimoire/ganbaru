<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Download from "@lucide/svelte/icons/download";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { backupSaveStatus, replacedVaultRestoreError } from "$lib/vault/backup-restore";
  import { earlierDataEntries, type EarlierDataEntry } from "$lib/vault/earlier-data";
  import {
    deleteReplacedVaultBackup,
    dismissDatabaseRollback,
    exportReplacedVaultBackup,
    formatVaultError,
    listDatabaseRollbacks,
    listKeptVaultFolders,
    listReplacedVaultBackups,
    pendingFlaggedRollbacks,
    putBackKeptVaultFolder,
    restoreDatabaseRollback,
    restoreReplacedVaultBackup,
    type DatabaseRollback,
    type KeptVaultFolder,
    type ReplacedVaultBackup,
  } from "$lib/vault/state";

  /**
   * Lists every copy of earlier data this device kept, newest first, under one heading: rollback copies of the
   * vault's database and, on Android, vaults a first sync replaced and whole vault folders set aside. Each row says
   * why the copy was kept and restores it.
   *
   * @param onRestored - Reloads the app after a restore replaced the active vault or database.
   * @param replaced - Whether to list the vaults a first sync replaced, which only Android keeps.
   * @param kept - Whether to list the whole vault folders set aside, which only Android keeps.
   */
  let {
    onRestored,
    replaced = false,
    kept = false,
  }: { onRestored: () => unknown; replaced?: boolean; kept?: boolean } = $props();

  type Pending =
    | { kind: "restoreRollback"; copy: DatabaseRollback }
    | { kind: "restoreReplaced"; backup: ReplacedVaultBackup }
    | { kind: "deleteReplaced"; backup: ReplacedVaultBackup }
    | { kind: "restoreKept"; folder: KeptVaultFolder };

  const localization = getLocalization();
  const { t } = localization;
  const BYTES_PER_MEGABYTE = 1_000_000;
  const buttonClass =
    "inline-flex h-(--control-height) shrink-0 items-center justify-center gap-1.5 rounded-md border border-border bg-card px-2.5 text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent focus:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-55 dark:bg-transparent";

  let entries = $state<EarlierDataEntry[]>([]);
  let flagged = $state<DatabaseRollback[]>([]);
  let pending = $state<Pending | null>(null);
  /** The key of the entry an action runs on. */
  let busy = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);

  async function load(): Promise<void> {
    const [rollbacks, replacedBackups, keptFolders] = await Promise.allSettled([
      listDatabaseRollbacks(),
      replaced ? listReplacedVaultBackups() : Promise.resolve([]),
      kept ? listKeptVaultFolders() : Promise.resolve([]),
    ]);
    const failure = [rollbacks, replacedBackups, keptFolders].find((result) => result.status === "rejected");
    if (failure) error = formatVaultError(failure.reason, "general", t);
    const restorable = rollbacks.status === "fulfilled" ? rollbacks.value.restorable : [];
    flagged = pendingFlaggedRollbacks(restorable);
    entries = earlierDataEntries({
      rollbacks: restorable,
      unreadable: rollbacks.status === "fulfilled" ? rollbacks.value.unreadable : [],
      replaced: replacedBackups.status === "fulfilled" ? replacedBackups.value : [],
      kept: keptFolders.status === "fulfilled" ? keptFolders.value : [],
    });
  }

  function details(at: number, sizeBytes: number): string {
    const size = formatNumber(localization.locale, sizeBytes / BYTES_PER_MEGABYTE, {
      style: "unit",
      unit: "megabyte",
      maximumFractionDigits: 1,
    });
    if (!Number.isFinite(at)) return size;
    const date = formatDateTime(localization.locale, new Date(at), { dateStyle: "medium", timeStyle: "short" });
    return `${date} · ${size}`;
  }

  function reason(entry: EarlierDataEntry): string {
    switch (entry.kind) {
      case "rollback":
        return rollbackReason(entry.copy);
      case "unreadable":
        return t("settings.data.rollbackUnreadable");
      case "replaced":
        return withName(t("settings.data.replacedVaultOrigin"), entry.backup.displayName);
      case "kept":
        return withName(t("settings.data.keptVaultOrigin"), entry.folder.displayName);
    }
  }

  function rollbackReason(copy: DatabaseRollback): string {
    switch (copy.origin) {
      case "replacement":
        return t("settings.data.rollbackOriginReplacement");
      case "upgrade":
        return t("settings.data.rollbackOriginUpgrade");
      case "reset":
        return t("settings.data.rollbackOriginReset");
    }
  }

  function withName(text: string, name: string | null): string {
    return name ? `${text} · ${name}` : text;
  }

  /** Runs an action on one entry, showing its error in place and listing the copies again afterwards. */
  async function run(key: string, action: () => Promise<boolean>, errorKind: "general" | "restore" | "backup"): Promise<void> {
    pending = null;
    busy = key;
    error = null;
    notice = null;
    try {
      if (await action()) {
        onRestored();
        return;
      }
    } catch (cause: unknown) {
      error = formatVaultError(cause, errorKind, t);
    }
    busy = null;
    await load();
  }

  function confirm(current: Pending): void {
    switch (current.kind) {
      case "restoreRollback":
        void run(`rollback:${current.copy.id}`, async () => {
          await restoreDatabaseRollback(current.copy.id);
          return true;
        }, "general");
        return;
      case "restoreReplaced":
        void run(`replaced:${current.backup.id}`, async () => {
          const outcome = await restoreReplacedVaultBackup(current.backup.id);
          if (outcome.kind === "restored") return true;
          error = replacedVaultRestoreError(outcome, t);
          return false;
        }, "restore");
        return;
      case "deleteReplaced":
        void run(`replaced:${current.backup.id}`, async () => {
          await deleteReplacedVaultBackup(current.backup.id);
          return false;
        }, "general");
        return;
      case "restoreKept":
        void run(`kept:${current.folder.id}`, async () => {
          await putBackKeptVaultFolder(current.folder.id);
          return true;
        }, "restore");
    }
  }

  function exportBackup(backup: ReplacedVaultBackup): void {
    void run(`replaced:${backup.id}`, async () => {
      const status = backupSaveStatus(await exportReplacedVaultBackup(backup.id), "downloads", t);
      if (status?.kind === "success") notice = status.message;
      else if (status) error = status.message;
      return false;
    }, "backup");
  }

  function dismiss(copy: DatabaseRollback): void {
    void run(`rollback:${copy.id}`, async () => {
      await dismissDatabaseRollback(copy.id);
      return false;
    }, "general");
  }

  function confirmation(current: Pending): { title: string; message: string; label: string } {
    switch (current.kind) {
      case "restoreRollback":
        return {
          title: t("settings.data.rollbackRestoreTitle"),
          message: t("settings.data.rollbackRestoreMessage"),
          label: t("settings.data.rollbackRestore"),
        };
      case "restoreReplaced":
        return {
          title: t("settings.data.replacedVaultRestoreTitle"),
          message: t("settings.data.replacedVaultRestoreMessage"),
          label: t("settings.data.rollbackRestore"),
        };
      case "deleteReplaced":
        return {
          title: t("settings.data.replacedVaultDeleteTitle"),
          message: t("settings.data.replacedVaultDeleteMessage"),
          label: t("settings.data.replacedVaultDelete"),
        };
      case "restoreKept":
        return {
          title: t("settings.data.keptVaultPutBackTitle"),
          message: t("settings.data.keptVaultPutBackMessage"),
          label: t("settings.data.rollbackRestore"),
        };
    }
  }

  $effect(() => {
    void load();
  });
</script>

{#snippet restoreButton(key: string, onclick: () => void)}
  <button type="button" {onclick} disabled={busy !== null} class={buttonClass}>
    {#if busy === key}
      <LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />
    {:else}
      <RotateCcw size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {/if}
    <span>{t("settings.data.rollbackRestore")}</span>
  </button>
{/snippet}

{#if entries.length > 0 || error}
  <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>

  <section class="flex flex-col gap-4">
    <div class="px-1">
      <h2 class="text-[0.866667rem] font-semibold text-foreground">{t("settings.data.rollbacksHeading")}</h2>
    </div>

    {#each flagged as copy (copy.id)}
      <div role="status" class="flex flex-col gap-2 px-1">
        <div class="flex items-start gap-2 text-[0.8rem] leading-5 text-foreground">
          <TriangleAlert size={14} strokeWidth={1.9} class="mt-0.5 shrink-0 text-muted-foreground" aria-hidden="true" />
          <span>{t("settings.data.rollbackFlagged", details(Date.parse(copy.createdAt), copy.sizeBytes))}</span>
        </div>
        <div class="flex flex-wrap justify-end gap-2">
          <button type="button" onclick={() => dismiss(copy)} disabled={busy !== null} class={buttonClass}>
            <Check size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
            {t("settings.data.rollbackKeepCurrent")}
          </button>
          {@render restoreButton(`flagged:${copy.id}`, () => { pending = { kind: "restoreRollback", copy }; })}
        </div>
      </div>
    {/each}

    <div class="flex flex-col gap-3">
      {#each entries as entry (entry.key)}
        <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-1 py-1">
          <div class="min-w-0 flex-1 text-[0.8rem] leading-5">
            <div class="text-foreground">{details(entry.at, entry.sizeBytes)}</div>
            <div class="text-muted-foreground">{reason(entry)}</div>
          </div>
          {#if entry.kind === "rollback"}
            {@render restoreButton(entry.key, () => { pending = { kind: "restoreRollback", copy: entry.copy }; })}
          {:else if entry.kind === "replaced"}
            <div class="flex shrink-0 gap-2">
              {@render restoreButton(entry.key, () => { pending = { kind: "restoreReplaced", backup: entry.backup }; })}
              <button type="button" onclick={() => exportBackup(entry.backup)} disabled={busy !== null} class={buttonClass}>
                <Download size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
                <span>{t("settings.data.replacedVaultExport")}</span>
              </button>
              <button
                type="button"
                onclick={() => { pending = { kind: "deleteReplaced", backup: entry.backup }; }}
                disabled={busy !== null}
                class={buttonClass}
              >
                <Trash2 size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
                <span>{t("settings.data.replacedVaultDelete")}</span>
              </button>
            </div>
          {:else if entry.kind === "kept"}
            {@render restoreButton(entry.key, () => { pending = { kind: "restoreKept", folder: entry.folder }; })}
          {/if}
        </div>
      {/each}
    </div>

    {#if notice}
      <p role="status" class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{notice}</p>
    {/if}
    {#if error}
      <Notice class="px-1 text-[0.8rem]" message={error} />
    {/if}
  </section>
{/if}

{#if pending}
  {@const current = pending}
  {@const text = confirmation(current)}
  <ConfirmDialog
    title={text.title}
    message={text.message}
    confirmLabel={text.label}
    cancelLabel={t("common.cancel")}
    onConfirm={() => confirm(current)}
    onCancel={() => { pending = null; }}
  />
{/if}
