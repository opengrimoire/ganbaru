import { invoke } from "@tauri-apps/api/core";
import {
  isPreservedDataOmissionMessage,
  timingTooLargeImportLabel,
  valueTooLargeImportLabel,
} from "$lib/calendar/bound-errors";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { userErrorMessage } from "$lib/i18n/user-errors";
import { getCalendar } from "$lib/stores/calendar.svelte";
import { getCalendars } from "$lib/stores/calendars.svelte";
import {
  EMPTY_CALENDAR_IMPORT_TOTALS,
  isCalendarImportBusy,
  runCalendarImport,
  type CalendarImportEntry,
  type CalendarImportEntryResult,
  type CalendarImportPhase,
  type CalendarImportSourceKind,
  type CalendarImportTotals,
} from "./calendar-import-flow";

const MAX_VISIBLE_IMPORT_WARNINGS = 8;

/** One surface's Calendar import: its progress, its warnings, and the control that starts it. */
export interface CalendarImport {
  readonly busy: boolean;
  /** The import control's text, which names the entry in flight while an import runs. */
  readonly label: string;
  /** The last import's warnings, in display language. */
  readonly warnings: readonly string[];
  clearWarnings(): void;
  /**
   * Picks `.ics` or `.zip` files and imports them, unless an import already runs.
   *
   * @returns Whether any calendar received entries, including the ones committed before a failure.
   */
  start(): Promise<boolean>;
}

/**
 * Creates the import state for one surface that offers Calendar import.
 *
 * @param onMessage - Shows how an import ended.
 */
export function createCalendarImport(onMessage: (message: string) => void): CalendarImport {
  const calendars = getCalendars();
  const calendar = getCalendar();
  const { t } = getLocalization();

  let phase = $state.raw<CalendarImportPhase>({ phase: "idle" });
  let warnings = $state.raw<readonly string[]>([]);

  /** Localized text for an import warning the Calendar recognizes, or null for other parser or backend detail. */
  function knownWarning(warning: string): string | null {
    const timingLabel = timingTooLargeImportLabel(warning);
    if (timingLabel !== null) return t("settings.calendars.eventTooManyChangedOccurrences", timingLabel);
    const valueLabel = valueTooLargeImportLabel(warning);
    if (valueLabel !== null) return t("settings.calendars.eventTooMuchData", valueLabel);
    if (isPreservedDataOmissionMessage(warning)) return t("settings.calendars.preservedDataTrimmed");
    return null;
  }

  /**
   * Recognized warnings are listed one by one. Other parser and backend warnings are English diagnostic text, so they
   * are counted in one localized line and kept in the console log.
   */
  function visibleWarnings(all: readonly string[]): string[] {
    const sources = Array.from(new Set(all));
    const known = sources.map(knownWarning).filter((warning): warning is string => warning !== null);
    const unique = Array.from(new Set(known));
    const otherCount = sources.length - known.length;
    if (otherCount > 0) unique.push(t("settings.calendars.otherImportWarnings", otherCount));
    const visible = unique.slice(0, MAX_VISIBLE_IMPORT_WARNINGS);
    const hiddenCount = unique.length - visible.length;
    if (hiddenCount > 0) visible.push(t("settings.calendars.moreWarnings", hiddenCount));
    return visible;
  }

  /**
   * Parse a single `.ics` payload and upsert it into a calendar grouping keyed by `entry.name`. Same code path for
   * plain `.ics` files and individual entries inside `.zip` bundles.
   */
  async function importEntry(
    entry: CalendarImportEntry,
    sourceKind: CalendarImportSourceKind,
  ): Promise<CalendarImportEntryResult> {
    const { parseIcs } = await import("$lib/calendar/ics/parser");
    const parsed = parseIcs(entry.contents);
    const hasPreservation = (parsed.preservation?.objects.length ?? 0) > 0;
    if (parsed.events.length === 0 && !hasPreservation) {
      return { ...EMPTY_CALENDAR_IMPORT_TOTALS, warnings: parsed.warnings };
    }
    const target = await calendars.findOrCreateImported(entry.name);
    const summary = await calendar.bulkImport(parsed.events, target.id, {
      preservation: parsed.preservation,
      sourceName: entry.name,
      sourceKind,
    });
    return {
      added: summary.added,
      updated: summary.updated,
      skippedOlder: summary.skippedOlder,
      calendars: 1,
      warnings: [...summary.warnings, ...parsed.warnings],
    };
  }

  function summarizeTotals(totals: CalendarImportTotals): string {
    const parts: string[] = [];
    if (totals.added) parts.push(t("settings.calendars.newEvents", totals.added));
    if (totals.updated) parts.push(t("settings.calendars.updatedEvents", totals.updated));
    if (totals.skippedOlder) parts.push(t("settings.calendars.olderSkipped", totals.skippedOlder));
    const summaryLine = parts.length > 0 ? parts.join(", ") : t("settings.calendars.noChanges");
    if (totals.calendars > 1) {
      return t("settings.calendars.importedCalendars", totals.calendars, summaryLine);
    }
    return t("settings.calendars.imported", summaryLine);
  }

  /** Shows the message and warnings for the phase an import ended in. */
  function report(outcome: CalendarImportPhase): void {
    if (outcome.phase === "failed") {
      console.error("ics import failed", outcome.error);
      onMessage(userErrorMessage(outcome.error, t("settings.calendars.importFailed")));
      return;
    }
    if (outcome.phase !== "done") return;
    const { totals } = outcome;
    for (const warning of totals.warnings) console.warn("[ics import]", warning);
    if (outcome.entryCount === 0) {
      onMessage(t("settings.calendars.noIcsFiles"));
      return;
    }
    warnings = visibleWarnings(totals.warnings);
    if (totals.calendars === 0) {
      onMessage(t("settings.calendars.noEventsFound"));
      return;
    }
    const summaryLine = summarizeTotals(totals);
    onMessage(totals.warnings.length > 0
      ? t("settings.calendars.withWarnings", summaryLine, totals.warnings.length)
      : summaryLine);
  }

  return {
    get busy() {
      return isCalendarImportBusy(phase);
    },
    get label() {
      if (phase.phase === "picking") return t("settings.calendars.importingCalendar");
      if (phase.phase === "importing") {
        return t("settings.calendars.importingEntry", phase.label, phase.index, phase.total);
      }
      return t("settings.calendars.importCalendar");
    },
    get warnings() {
      return warnings;
    },
    clearWarnings() {
      warnings = [];
    },
    async start() {
      if (isCalendarImportBusy(phase)) return false;
      warnings = [];
      const outcome = await runCalendarImport({
        pick: () => invoke<CalendarImportEntry[] | null>("vault_pick_and_read_ics_import"),
        importEntry,
        onPhase: (next) => {
          phase = next;
        },
      });
      report(outcome);
      return (outcome.phase === "done" || outcome.phase === "failed") && outcome.totals.calendars > 0;
    },
  };
}
