import type { DistractionsCategoryLimitRow, DistractionsLimitPeriod, DistractionsUsageLimit } from "$lib/distractions";

/** What both layouts of the limits screen show and report. */
export interface WelcomeOwnLimitsListProps {
  /** One row per category, with its limit once it has one. */
  rows: readonly DistractionsCategoryLimitRow[];
  /** The limits that count anything else than one category. */
  groups: readonly DistractionsUsageLimit[];
  /** Whether usage limits apply at all; while they do not, every limit shows as off. */
  limitsEnabled: boolean;
  /** A time with its period, such as an hour a day. */
  timeLabel: (period: DistractionsLimitPeriod, minutes: number) => string;
  /** The names of everything a limit counts. */
  sourcesLabel: (limit: DistractionsUsageLimit) => string;
  onCategoryEnabled: (categoryId: string, enabled: boolean) => void;
  onGroupEnabled: (limitId: string, enabled: boolean) => void;
  /** Sets one time of a limit, or removes it with `null`; a limit keeps at least one time. */
  onTimeChange: (limitId: string, period: DistractionsLimitPeriod, minutes: number | null) => void;
  /** Opens a limit to edit, or a new one for `null`. */
  onOpenGroup: (limit: DistractionsUsageLimit | null) => void;
}
