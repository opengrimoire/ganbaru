import type { DatabaseRollback, KeptVaultFolder, ReplacedVaultBackup, UnreadableDatabaseRollback } from "./state";

/**
 * One copy of earlier data this device kept and can bring back: a rollback copy of the vault's database, a copy
 * that cannot be read, a vault a first sync replaced, or a whole vault folder set aside.
 */
export type EarlierDataEntry =
  | { kind: "rollback"; key: string; at: number; sizeBytes: number; copy: DatabaseRollback }
  | { kind: "unreadable"; key: string; at: number; sizeBytes: number; copy: UnreadableDatabaseRollback }
  | { kind: "replaced"; key: string; at: number; sizeBytes: number; backup: ReplacedVaultBackup }
  | { kind: "kept"; key: string; at: number; sizeBytes: number; folder: KeptVaultFolder };

/** The kept copies of each kind, as their listings returned them. */
export interface EarlierDataSources {
  rollbacks: readonly DatabaseRollback[];
  unreadable: readonly UnreadableDatabaseRollback[];
  replaced: readonly ReplacedVaultBackup[];
  kept: readonly KeptVaultFolder[];
}

/** Reads a rollback's creation time, placing a time that cannot be read after every dated copy. */
function rollbackTime(createdAt: string): number {
  const time = Date.parse(createdAt);
  return Number.isNaN(time) ? Number.NEGATIVE_INFINITY : time;
}

/**
 * Merges every kind of kept copy into one list, newest first. Keys carry the kind, since each kind numbers its
 * copies on its own.
 */
export function earlierDataEntries(sources: EarlierDataSources): EarlierDataEntry[] {
  const entries: EarlierDataEntry[] = [
    ...sources.rollbacks.map((copy) => ({
      kind: "rollback" as const,
      key: `rollback:${copy.id}`,
      at: rollbackTime(copy.createdAt),
      sizeBytes: copy.sizeBytes,
      copy,
    })),
    ...sources.unreadable.map((copy) => ({
      kind: "unreadable" as const,
      key: `unreadable:${copy.id}`,
      at: rollbackTime(copy.createdAt),
      sizeBytes: copy.sizeBytes,
      copy,
    })),
    ...sources.replaced.map((backup) => ({
      kind: "replaced" as const,
      key: `replaced:${backup.id}`,
      at: backup.replacedAtMs,
      sizeBytes: backup.sizeBytes,
      backup,
    })),
    ...sources.kept.map((folder) => ({
      kind: "kept" as const,
      key: `kept:${folder.id}`,
      at: folder.keptAtMs,
      sizeBytes: folder.sizeBytes,
      folder,
    })),
  ];
  return entries.sort((left, right) => right.at - left.at);
}
