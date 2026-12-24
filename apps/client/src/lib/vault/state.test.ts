import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...(args as [string, unknown])),
}));

async function loadModule() {
  return await import("./state");
}

beforeEach(() => {
  vi.resetModules();
  invokeMock.mockReset();
});

describe("vault state api", () => {
  it("formats non-empty default folder errors with default-specific guidance", async () => {
    const { formatVaultError } = await loadModule();

    expect(
      formatVaultError(
        "selected folder is not empty and is not a Ganbaru folder",
        "default",
      ),
    ).toBe(
      "The default folder contains other files. Move them or choose another folder.",
    );
  });

  it("formats import and marker errors as user-facing folder guidance", async () => {
    const { formatVaultError } = await loadModule();

    expect(formatVaultError("selected folder is not a Ganbaru folder", "import")).toBe(
      "Not a Ganbaru folder. Choose your previous app folder.",
    );
    expect(
      formatVaultError(
        "read Ganbaru folder marker: No such file or directory (os error 2)",
        "import",
      ),
    ).toBe(
      "Can't identify this folder. Choose the main Ganbaru folder.",
    );
    expect(formatVaultError("parse Ganbaru folder marker: expected value", "import")).toBe(
      "This folder's information is damaged. Restore a backup or choose another.",
    );
    expect(formatVaultError("the database was written by a newer version of Ganbaru")).toBe(
      "This folder needs a newer app version. Update Ganbaru.",
    );
  });

  it("formats permission and database errors without raw backend text", async () => {
    const { formatVaultError } = await loadModule();

    expect(formatVaultError("read Ganbaru folder: Permission denied")).toBe(
      "Can't access this folder. Check permissions or choose another.",
    );
    expect(
      formatVaultError("run database migrations: file is not a database", "startup"),
    ).toBe(
      "Can't open this folder's data. Restore a backup or choose another.",
    );
  });

  it("keeps unexpected backend details out of the setup message", async () => {
    const { formatVaultError } = await loadModule();

    expect(formatVaultError("unable to read /private/folder: internal error", "startup")).toBe(
      "Can't open this folder. Choose another or import an existing one.",
    );
  });

  it("shows localized text the frontend already produced", async () => {
    const { formatVaultError } = await loadModule();
    const { LocalizedError } = await import("$lib/i18n/user-errors");

    expect(formatVaultError(new Error("wrapped", { cause: new LocalizedError("Localized") }))).toBe(
      "Localized",
    );
  });

  it("gives a short recovery action for a missing folder", async () => {
    const { formatVaultError } = await loadModule();

    expect(formatVaultError("canonicalize Ganbaru folder path: No such file", "startup")).toBe(
      "Folder not found. Choose another or import an existing one.",
    );
  });

  it("explains a vault another Ganbaru app holds before generic folder guidance", async () => {
    const { formatVaultError } = await loadModule();
    const expected =
      "This folder is open in another Ganbaru app. Close that app or choose another folder.";

    expect(formatVaultError("this vault is open in another Ganbaru app", "change")).toBe(expected);
    expect(
      formatVaultError(new Error("this vault is open in another Ganbaru app"), "startup"),
    ).toBe(expected);
  });

  it("explains a vault that held data but lost its database instead of generic database guidance", async () => {
    const { formatVaultError } = await loadModule();
    const native =
      "this Ganbaru folder held data but its database is missing or empty, so it was not opened; restore a backup or a rollback copy into it";
    const expected =
      "This folder's data is missing, so it wasn't opened to avoid starting over empty. Choose another folder or import a copy.";

    expect(formatVaultError(native, "startup")).toBe(expected);
    expect(formatVaultError(new Error(`run database migrations: ${native}`), "change")).toBe(expected);
  });

  it("recognizes a vault that lost its database from the native text however it arrives", async () => {
    const { isLostVaultDatabaseError } = await loadModule();
    const native =
      "this Ganbaru folder held data but its database is missing or empty, so it was not opened; restore a backup or a rollback copy into it";

    expect(isLostVaultDatabaseError(native)).toBe(true);
    expect(isLostVaultDatabaseError(new Error(`run database migrations: ${native.toUpperCase()}`))).toBe(true);
    expect(isLostVaultDatabaseError("database is locked")).toBe(false);
    expect(isLostVaultDatabaseError(null)).toBe(false);
  });

  it("reads the vault lock status and rejects unknown values", async () => {
    const { getVaultLockStatus, parseVaultLockStatus } = await loadModule();

    for (const status of ["notHeld", "exclusive", "unsupported"]) {
      expect(parseVaultLockStatus(status)).toBe(status);
    }
    for (const value of ["Exclusive", "", null, undefined, 1, { status: "exclusive" }]) {
      expect(() => parseVaultLockStatus(value)).toThrow("vault lock status response is invalid");
    }

    invokeMock.mockResolvedValue("unsupported");
    await expect(getVaultLockStatus()).resolves.toBe("unsupported");
    expect(invokeMock).toHaveBeenCalledWith("vault_lock_status");
  });

  it("accepts complete vault info responses", async () => {
    invokeMock.mockResolvedValue({
      path: "/home/user/Documents/Ganbaru",
      databasePath: "/home/user/Documents/Ganbaru/ganbaru.sqlite",
      vaultId: "vault-1",
      displayName: "Ganbaru",
      created: false,
    });
    const { getActiveVaultInfo, getCachedActiveVaultInfo } = await loadModule();

    expect(getCachedActiveVaultInfo()).toBeUndefined();

    await expect(getActiveVaultInfo()).resolves.toEqual({
      path: "/home/user/Documents/Ganbaru",
      databasePath: "/home/user/Documents/Ganbaru/ganbaru.sqlite",
      vaultId: "vault-1",
      displayName: "Ganbaru",
      created: false,
    });
    expect(getCachedActiveVaultInfo()).toEqual({
      path: "/home/user/Documents/Ganbaru",
      databasePath: "/home/user/Documents/Ganbaru/ganbaru.sqlite",
      vaultId: "vault-1",
      displayName: "Ganbaru",
      created: false,
    });
  });

  it("rejects incomplete vault info responses", async () => {
    invokeMock.mockResolvedValue({
      path: "/home/user/Documents/Ganbaru",
      databasePath: "/home/user/Documents/Ganbaru/ganbaru.sqlite",
      vaultId: "vault-1",
    });
    const { getActiveVaultInfo } = await loadModule();

    await expect(getActiveVaultInfo()).rejects.toThrow("vault info response is incomplete");
  });

  it("reads the default vault location with the system's place names", async () => {
    invokeMock.mockResolvedValue({
      path: "/home/user/Documentos/Ganbaru",
      parentPath: "/home/user/Documentos",
      folderName: "Ganbaru",
      developmentBuild: false,
      places: { desktop: "Escritorio", downloads: "Descargas", pictures: null },
    });
    const { getDefaultVaultLocation } = await loadModule();

    await expect(getDefaultVaultLocation()).resolves.toEqual({
      path: "/home/user/Documentos/Ganbaru",
      parentPath: "/home/user/Documentos",
      folderName: "Ganbaru",
      developmentBuild: false,
      places: { desktop: "Escritorio", downloads: "Descargas", pictures: null },
    });
  });

  it("treats blank or malformed place names as missing places", async () => {
    invokeMock.mockResolvedValue({
      path: "C:\\Users\\user\\Documents\\Ganbaru",
      parentPath: "C:\\Users\\user\\Documents",
      folderName: "Ganbaru",
      developmentBuild: true,
      places: { desktop: " ", downloads: 7, pictures: "Pictures" },
    });
    const { getDefaultVaultLocation } = await loadModule();

    await expect(getDefaultVaultLocation()).resolves.toMatchObject({
      places: { desktop: null, downloads: null, pictures: "Pictures" },
    });
  });

  it("rejects a default vault location without places", async () => {
    invokeMock.mockResolvedValue({
      path: "/home/user/Documents/Ganbaru",
      parentPath: "/home/user/Documents",
      folderName: "Ganbaru",
      developmentBuild: false,
    });
    const { getDefaultVaultLocation } = await loadModule();

    await expect(getDefaultVaultLocation()).rejects.toThrow("default folder response is incomplete");
  });
});

describe("database rollbacks", () => {
  const rollback = {
    id: "20261018T070005000Z",
    createdAt: "2026-10-18T07:00:05.000Z",
    sizeBytes: 4096,
    origin: "reset",
    flagged: false,
    dismissed: false,
  };

  const unreadable = { id: "20261016T070005000Z", createdAt: "2026-10-16T07:00:05.000Z", sizeBytes: 2048 };
  const listing = (restorable: unknown[], unreadableCopies: unknown[] = []) => ({
    restorable,
    unreadable: unreadableCopies,
  });

  it("lists rollbacks in the order Rust returned", async () => {
    const { listDatabaseRollbacks } = await loadModule();
    const older = { ...rollback, id: "20261017T070005000Z", createdAt: "2026-10-17T07:00:05.000Z" };
    invokeMock.mockResolvedValueOnce(listing([rollback, older], [unreadable]));
    await expect(listDatabaseRollbacks()).resolves.toEqual({
      restorable: [rollback, older],
      unreadable: [unreadable],
    });
    expect(invokeMock).toHaveBeenCalledWith("vault_database_rollbacks");
  });

  it("rejects malformed rollback entries", async () => {
    const { parseDatabaseRollbacks } = await loadModule();
    const restorable = (entry: unknown) => () => parseDatabaseRollbacks(listing([entry]));
    expect(() => parseDatabaseRollbacks(null)).toThrow("not an object");
    expect(() => parseDatabaseRollbacks([rollback])).toThrow("not an object");
    expect(() => parseDatabaseRollbacks({ restorable: [] })).toThrow("not a list");
    expect(() => parseDatabaseRollbacks({ unreadable: [] })).toThrow("not a list");
    expect(restorable("x")).toThrow("not an object");
    expect(restorable({ ...rollback, id: "" })).toThrow("incomplete");
    expect(restorable({ ...rollback, createdAt: "yesterday" })).toThrow("incomplete");
    expect(restorable({ ...rollback, sizeBytes: -1 })).toThrow("incomplete");
    expect(restorable({ ...rollback, sizeBytes: 1.5 })).toThrow("incomplete");
    expect(restorable({ ...rollback, origin: "sideload" })).toThrow("incomplete");
    expect(parseDatabaseRollbacks(listing([{ ...rollback, origin: "upgrade" }])).restorable[0]?.origin).toBe("upgrade");
    expect(restorable({ ...rollback, flagged: "yes" })).toThrow("incomplete");
    const { dismissed: _omitted, ...withoutDismissed } = rollback;
    expect(restorable(withoutDismissed)).toThrow("incomplete");
    expect(restorable(unreadable)).toThrow("incomplete");
  });

  it("reads unreadable copies by their date and size alone and rejects malformed ones", async () => {
    const { parseDatabaseRollbacks } = await loadModule();
    expect(parseDatabaseRollbacks(listing([], [{ ...unreadable, origin: "reset" }])).unreadable).toEqual([unreadable]);
    expect(() => parseDatabaseRollbacks(listing([], ["x"]))).toThrow("not an object");
    expect(() => parseDatabaseRollbacks(listing([], [{ ...unreadable, id: "" }]))).toThrow("incomplete");
    expect(() => parseDatabaseRollbacks(listing([], [{ ...unreadable, createdAt: "soon" }]))).toThrow("incomplete");
    expect(() => parseDatabaseRollbacks(listing([], [{ ...unreadable, sizeBytes: -1 }]))).toThrow("incomplete");
  });

  it("reports only undismissed flagged replacement copies", async () => {
    const { parseDatabaseRollbacks, pendingFlaggedRollbacks } = await loadModule();
    const flagged = { ...rollback, id: "20261018T080005000Z", origin: "replacement", flagged: true };
    const dismissed = { ...flagged, id: "20261018T090005000Z", dismissed: true };
    const plain = { ...rollback, origin: "replacement" };
    const parsed = parseDatabaseRollbacks(listing([dismissed, flagged, plain, rollback], [unreadable]));
    expect(pendingFlaggedRollbacks(parsed.restorable).map((entry) => entry.id)).toEqual([flagged.id]);
  });

  it("dismisses a flagged rollback by its ID only", async () => {
    const { dismissDatabaseRollback } = await loadModule();
    invokeMock.mockResolvedValueOnce(undefined);
    await dismissDatabaseRollback(rollback.id);
    expect(invokeMock).toHaveBeenCalledWith("vault_dismiss_database_rollback", { id: rollback.id });
  });

  it("restores a rollback by its ID only", async () => {
    const { restoreDatabaseRollback } = await loadModule();
    invokeMock.mockResolvedValueOnce(undefined);
    await restoreDatabaseRollback(rollback.id);
    expect(invokeMock).toHaveBeenCalledWith("vault_restore_database_rollback", { id: rollback.id });
  });
});

describe("kept vault folders", () => {
  const folder = {
    id: "Ganbaru before replacement 1761700000",
    displayName: "Ganbaru",
    keptAtMs: 1_761_700_000_000,
    sizeBytes: 4096,
  };

  it("lists kept folders in the order Rust returned, with or without a vault name", async () => {
    const { listKeptVaultFolders } = await loadModule();
    const unnamed = { ...folder, id: "Ganbaru before replacement 1761600000", displayName: null };
    invokeMock.mockResolvedValueOnce([folder, unnamed]);
    await expect(listKeptVaultFolders()).resolves.toEqual([folder, unnamed]);
    expect(invokeMock).toHaveBeenCalledWith("vault_kept_folders");
  });

  it("rejects malformed kept folder entries", async () => {
    const { parseKeptVaultFolders } = await loadModule();
    expect(() => parseKeptVaultFolders(null)).toThrow("not a list");
    expect(() => parseKeptVaultFolders(["folder"])).toThrow("not an object");
    expect(() => parseKeptVaultFolders([{ ...folder, id: "" }])).toThrow("incomplete");
    expect(() => parseKeptVaultFolders([{ ...folder, displayName: " " }])).toThrow("incomplete");
    expect(() => parseKeptVaultFolders([{ ...folder, keptAtMs: 1.5 }])).toThrow("incomplete");
    expect(() => parseKeptVaultFolders([{ ...folder, sizeBytes: -1 }])).toThrow("incomplete");
  });

  it("starts a new vault and activates the vault Rust returned", async () => {
    const { getCachedActiveVaultInfo, startNewVaultAfterLostDatabase } = await loadModule();
    const info = {
      path: "/data/ganbaru/Ganbaru",
      databasePath: "/data/ganbaru/Ganbaru/ganbaru.sqlite",
      vaultId: "vault-2",
      displayName: "Ganbaru",
      created: true,
    };
    invokeMock.mockResolvedValueOnce(info);
    await expect(startNewVaultAfterLostDatabase()).resolves.toEqual(info);
    expect(invokeMock).toHaveBeenCalledWith("vault_start_new_after_lost_database");
    expect(getCachedActiveVaultInfo()).toEqual(info);
    invokeMock.mockResolvedValueOnce({ path: "/data/ganbaru/Ganbaru" });
    await expect(startNewVaultAfterLostDatabase()).rejects.toThrow();
  });

  it("explains that a synced phone must leave sync before starting a new vault", async () => {
    const { formatVaultError } = await loadModule();
    expect(
      formatVaultError("this phone syncs with other devices; remove it from sync before starting a new vault"),
    ).toBe("This phone syncs with other devices. Remove it from sync first, then start a new vault.");
  });

  it("puts a kept folder back by its identifier and activates the vault Rust returned", async () => {
    const { getCachedActiveVaultInfo, putBackKeptVaultFolder } = await loadModule();
    const info = {
      path: "/data/ganbaru/Ganbaru",
      databasePath: "/data/ganbaru/Ganbaru/ganbaru.sqlite",
      vaultId: "vault-1",
      displayName: "Ganbaru",
      created: false,
    };
    invokeMock.mockResolvedValueOnce(info);
    await expect(putBackKeptVaultFolder(folder.id)).resolves.toEqual(info);
    expect(invokeMock).toHaveBeenCalledWith("vault_put_back_kept_folder", { id: folder.id });
    expect(getCachedActiveVaultInfo()).toEqual(info);
    invokeMock.mockResolvedValueOnce({ path: "/data/ganbaru/Ganbaru" });
    await expect(putBackKeptVaultFolder(folder.id)).rejects.toThrow();
  });
});

describe("replaced vault backups", () => {
  const backup = {
    id: "replaced-1761700000000.ganbaru-backup",
    displayName: "Ganbaru",
    replacedAtMs: 1_761_700_000_000,
    sizeBytes: 8192,
  };

  it("lists backups in the order Rust returned, with or without a vault name", async () => {
    const { listReplacedVaultBackups } = await loadModule();
    const unnamed = { ...backup, id: "replaced-1761600000000.ganbaru-backup", displayName: null };
    invokeMock.mockResolvedValueOnce([backup, unnamed]);
    await expect(listReplacedVaultBackups()).resolves.toEqual([backup, unnamed]);
    expect(invokeMock).toHaveBeenCalledWith("vault_replaced_backups");
  });

  it("rejects malformed backup entries", async () => {
    const { parseReplacedVaultBackups } = await loadModule();
    expect(() => parseReplacedVaultBackups({})).toThrow("not a list");
    expect(() => parseReplacedVaultBackups([7])).toThrow("not an object");
    expect(() => parseReplacedVaultBackups([{ ...backup, id: " " }])).toThrow("incomplete");
    expect(() => parseReplacedVaultBackups([{ ...backup, displayName: "" }])).toThrow("incomplete");
    expect(() => parseReplacedVaultBackups([{ ...backup, displayName: 3 }])).toThrow("incomplete");
    expect(() => parseReplacedVaultBackups([{ ...backup, replacedAtMs: -1 }])).toThrow("incomplete");
    expect(() => parseReplacedVaultBackups([{ ...backup, sizeBytes: 0.5 }])).toThrow("incomplete");
  });

  it("exports a backup by its ID and validates the saved file", async () => {
    const { exportReplacedVaultBackup } = await loadModule();
    invokeMock.mockResolvedValueOnce({ kind: "saved", fileName: "replaced.ganbaru-backup" });
    await expect(exportReplacedVaultBackup(backup.id)).resolves.toEqual({
      kind: "saved",
      fileName: "replaced.ganbaru-backup",
    });
    expect(invokeMock).toHaveBeenCalledWith("vault_export_replaced_backup", { id: backup.id });
    invokeMock.mockResolvedValueOnce({ kind: "saved", fileName: " " });
    await expect(exportReplacedVaultBackup(backup.id)).rejects.toThrow("incomplete");
  });

  it("replaced export reports a refused outcome", async () => {
    const { exportReplacedVaultBackup } = await loadModule();
    invokeMock.mockResolvedValueOnce({ kind: "refused", reason: "noRecoveryKit" });
    await expect(exportReplacedVaultBackup(backup.id)).resolves.toEqual({
      kind: "refused",
      reason: "noRecoveryKit",
    });
    invokeMock.mockResolvedValueOnce({ kind: "refused", reason: "other" });
    await expect(exportReplacedVaultBackup(backup.id)).rejects.toThrow("unknown");
  });

  it("deletes a backup by its ID only", async () => {
    const { deleteReplacedVaultBackup } = await loadModule();
    invokeMock.mockResolvedValueOnce(undefined);
    await deleteReplacedVaultBackup(backup.id);
    expect(invokeMock).toHaveBeenCalledWith("vault_delete_replaced_backup", { id: backup.id });
  });

  it("restores a backup by its ID and returns a refusal for an enrolled phone", async () => {
    const { restoreReplacedVaultBackup } = await loadModule();
    invokeMock.mockResolvedValueOnce({ kind: "refused", reason: "enrolledAndroid" });
    await expect(restoreReplacedVaultBackup(backup.id)).resolves.toEqual({
      kind: "refused",
      reason: "enrolledAndroid",
    });
    expect(invokeMock).toHaveBeenCalledWith("vault_restore_replaced_backup", { id: backup.id });
    invokeMock.mockResolvedValueOnce({ kind: "restored", placement: "elsewhere" });
    await expect(restoreReplacedVaultBackup(backup.id)).rejects.toThrow("unknown");
  });

  it("asks a synced phone to leave sync before it restores another vault's rollback copy", async () => {
    const { formatVaultError } = await loadModule();
    expect(
      formatVaultError(
        "this phone syncs with other devices; remove it from sync before restoring another vault",
      ),
    ).toBe("This phone syncs with other devices. Remove it from sync first, then restore.");
  });

  it("asks an anchor to hand over before a rollback that would undo what others follow", async () => {
    const { formatVaultError } = await loadModule();
    expect(
      formatVaultError(
        "this device anchors other live devices and the rollback copy is behind its authorization head; hand the anchor over or remove those devices first",
        "restore",
      ),
    ).toBe(
      "This is the main device, and this copy would undo changes your other devices already follow. Make another device the main one or remove those devices, then restore.",
    );
  });
});

describe("encrypted backups", () => {
  const vault = {
    path: "/home/user/Restored",
    databasePath: "/home/user/Restored/ganbaru.sqlite",
    vaultId: "vault-restored",
    displayName: "Restored",
    created: false,
  };

  it("parses every save outcome and rejects unknown refusals", async () => {
    const { parseBackupSaveOutcome } = await loadModule();
    expect(parseBackupSaveOutcome({ kind: "cancelled" })).toEqual({ kind: "cancelled" });
    expect(parseBackupSaveOutcome({ kind: "saved", fileName: "a.ganbaru-backup" })).toEqual({
      kind: "saved",
      fileName: "a.ganbaru-backup",
    });
    expect(parseBackupSaveOutcome({ kind: "refused", reason: "noRecoveryKit" })).toEqual({
      kind: "refused",
      reason: "noRecoveryKit",
    });
    expect(() => parseBackupSaveOutcome({ kind: "refused", reason: "other" })).toThrow("unknown");
    expect(() => parseBackupSaveOutcome({ kind: "saved", fileName: " " })).toThrow("incomplete");
    expect(() => parseBackupSaveOutcome({ kind: "written" })).toThrow("unknown");
    expect(() => parseBackupSaveOutcome(null)).toThrow("not an object");
  });

  it("requires a token and a kit flag on a ready inspection", async () => {
    const { parseBackupInspection } = await loadModule();
    expect(parseBackupInspection({ kind: "ready", token: "t1", needsKit: true })).toEqual({
      kind: "ready",
      token: "t1",
      needsKit: true,
    });
    expect(() => parseBackupInspection({ kind: "ready", token: "t1" })).toThrow("incomplete");
    expect(() => parseBackupInspection({ kind: "ready", token: "", needsKit: false })).toThrow(
      "incomplete",
    );
    expect(parseBackupInspection({ kind: "refused", reason: "notBackup" })).toEqual({
      kind: "refused",
      reason: "notBackup",
    });
  });

  it("validates the restored vault and its placement", async () => {
    const { parseBackupRestoreOutcome } = await loadModule();
    expect(
      parseBackupRestoreOutcome({ kind: "restored", vault, placement: "independentCopy" }),
    ).toEqual({ kind: "restored", vault, placement: "independentCopy" });
    expect(() =>
      parseBackupRestoreOutcome({ kind: "restored", vault, placement: "merged" }),
    ).toThrow("placement");
    expect(() =>
      parseBackupRestoreOutcome({ kind: "restored", vault: { ...vault, vaultId: "" }, placement: "inPlace" }),
    ).toThrow("incomplete");
  });

  it("sends the inspected token and kit, and caches the restored vault as active", async () => {
    const { getCachedActiveVaultInfo, restoreInspectedBackup } = await loadModule();
    invokeMock.mockResolvedValueOnce({ kind: "restored", vault, placement: "inPlace" });
    await expect(restoreInspectedBackup("t1", "KIT")).resolves.toEqual({
      kind: "restored",
      vault,
      placement: "inPlace",
    });
    expect(invokeMock).toHaveBeenCalledWith("vault_restore_backup", { token: "t1", kit: "KIT" });
    expect(getCachedActiveVaultInfo()).toEqual(vault);
  });

  it("leaves the cached vault alone after a refused restore", async () => {
    const { getCachedActiveVaultInfo, restoreInspectedBackup } = await loadModule();
    invokeMock.mockResolvedValueOnce({ kind: "refused", reason: "wrongKit" });
    await expect(restoreInspectedBackup("t1", null)).resolves.toEqual({
      kind: "refused",
      reason: "wrongKit",
    });
    expect(invokeMock).toHaveBeenCalledWith("vault_restore_backup", { token: "t1", kit: null });
    expect(getCachedActiveVaultInfo()).toBeUndefined();
  });
});
