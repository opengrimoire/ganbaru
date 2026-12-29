import type { DistractionsCategoryLimitRow, DistractionsUsageLimit } from "$lib/distractions";

/** What both layouts of the daily limits screen show and report. */
export interface WelcomeOwnLimitsListProps {
  /** One row per category, with its limit once it has one. */
  rows: readonly DistractionsCategoryLimitRow[];
  /** The limits that count anything else than one category. */
  groups: readonly DistractionsUsageLimit[];
  /** Whether usage limits apply at all; while they do not, every limit shows as off. */
  limitsEnabled: boolean;
  /** The time of a limit with its period, such as an hour a day. */
  timeLabel: (limit: DistractionsUsageLimit) => string;
  /** The names of everything a limit counts. */
  sourcesLabel: (limit: DistractionsUsageLimit) => string;
  onCategoryEnabled: (categoryId: string, enabled: boolean) => void;
  onGroupEnabled: (limitId: string, enabled: boolean) => void;
  onMinutesChange: (limitId: string, minutes: number) => void;
  /** Opens a limit to edit, or a new one for `null`. */
  onOpenGroup: (limit: DistractionsUsageLimit | null) => void;
}
