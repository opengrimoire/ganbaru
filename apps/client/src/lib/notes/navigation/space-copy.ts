import type { NotesMoveSpaces } from "$lib/api/notes/knowledge";
import type { NotesFailure } from "$lib/notes/failure";
import type { NotesMovePageRequest } from "$lib/notes/types";

/** Why a move into another space is refused without a copy offer. */
export type NotesSpaceCopyRefusal =
  | { reason: "notPermitted" }
  | { reason: "sharedSubpages"; subpageTitles: readonly (string | null)[] }
  | { reason: "blockAcrossSpaces" }
  | { reason: "checkFailed"; failure: NotesFailure };

/** The page a copy across spaces is for, where the copy goes, and what the move changes. */
export interface NotesSpaceCopySubject {
  pageId: string;
  title: string;
  destination: NotesMovePageRequest;
  /** The project the move started in, so the copy is selected and notices show only while it is still open. */
  projectId: string | null;
  spaces: NotesMoveSpaces;
}

interface InFlight {
  token: number;
  subject: NotesSpaceCopySubject;
  /** A further move across spaces was asked for while this one runs and was turned away. */
  busyOffer: boolean;
}

interface StepFailure {
  failure: NotesFailure;
  /** False for a refusal that a retry cannot change, such as missing access. */
  retryable: boolean;
}

/**
 * A page moved into another space cannot move there, since a move never changes who sees a row. It is copied to the
 * destination, the copy is selected, and the original goes to Trash once the copy landed. The flow is one value with
 * one owner; every phase keeps the token it was started with, so a late answer lands only on its own flow, and while
 * a flow runs another move across spaces is turned away visibly instead of replacing it.
 */
export type NotesSpaceCopy =
  | { phase: "idle" }
  | { phase: "checking"; token: number; busyOffer: boolean }
  | ({ phase: "confirming" } & InFlight)
  | { phase: "refused"; token: number; title: string; projectId: string | null; refusal: NotesSpaceCopyRefusal }
  | ({ phase: "copying" } & InFlight)
  | ({ phase: "copyFailed" } & InFlight & StepFailure)
  | ({ phase: "trashing"; copyId: string } & InFlight)
  | ({ phase: "trashFailed"; copyId: string } & InFlight & StepFailure)
  | { phase: "copied"; token: number; subject: NotesSpaceCopySubject; copyId: string };

/** No copy in flight. */
export const IDLE_SPACE_COPY: NotesSpaceCopy = { phase: "idle" };

type BusySpaceCopy = Extract<NotesSpaceCopy, { busyOffer: boolean }>;

/** Whether a flow is running or waiting on the person, so a new move across spaces must not start. */
export function isSpaceCopyBusy(copy: NotesSpaceCopy): copy is BusySpaceCopy {
  return "busyOffer" in copy;
}

/**
 * Starts checking a move under `token`. A flow already running keeps going and only records the turned-away move, so
 * its own progress and failures stay where they are.
 */
export function beginSpaceCopyCheck(copy: NotesSpaceCopy, token: number): NotesSpaceCopy {
  if (isSpaceCopyBusy(copy)) return { ...copy, busyOffer: true };
  return { phase: "checking", token, busyOffer: false };
}

/** Ends a check that failed or found the move staying in its space; any other flow stays as it is. */
export function endSpaceCopyCheck(copy: NotesSpaceCopy, token: number): NotesSpaceCopy {
  return copy.phase === "checking" && copy.token === token ? IDLE_SPACE_COPY : copy;
}

/** Lands what the check found for `subject`: a confirmation when the copy may be offered, a refusal otherwise. */
export function settleSpaceCopyCheck(copy: NotesSpaceCopy, token: number, subject: NotesSpaceCopySubject): NotesSpaceCopy {
  if (copy.phase !== "checking" || copy.token !== token) return copy;
  const { spaces } = subject;
  if (spaces.verdict === "allowed") return { phase: "confirming", token, busyOffer: copy.busyOffer, subject };
  const refusal: NotesSpaceCopyRefusal = spaces.verdict === "sharedSubpages"
    ? { reason: "sharedSubpages", subpageTitles: spaces.sharedSubpages.map((subpage) => subpage.title) }
    : { reason: "notPermitted" };
  return { phase: "refused", token, title: subject.title, projectId: subject.projectId, refusal };
}

/**
 * Refuses a block move into another page without a copy offer: a block that is not a page crossing into another
 * space, or a move whose space check failed, which stays put rather than queue a save the guard may refuse. A
 * running flow only records the attempt.
 */
export function refuseSpaceCopyBlock(
  copy: NotesSpaceCopy,
  token: number,
  projectId: string | null,
  refusal: Extract<NotesSpaceCopyRefusal, { reason: "blockAcrossSpaces" | "checkFailed" }>,
): NotesSpaceCopy {
  if (isSpaceCopyBusy(copy)) return { ...copy, busyOffer: true };
  return { phase: "refused", token, title: "", projectId, refusal };
}

/** Starts the copy from a confirmation or retries a failed one that a retry can change; any other phase stays. */
export function startSpaceCopy(copy: NotesSpaceCopy): NotesSpaceCopy {
  if (copy.phase !== "confirming" && !(copy.phase === "copyFailed" && copy.retryable)) return copy;
  const { token, busyOffer, subject } = copy;
  return { phase: "copying", token, busyOffer, subject };
}

/** The outcome of one step: the copy's id after a copy, nothing after the original went to Trash. */
export type SpaceCopyOutcome<Value> = { ok: true; value: Value } | ({ ok: false } & StepFailure);

/**
 * Lands the copy's outcome when it belongs to the copy in flight: a copy that landed moves on to Trash the original,
 * a failed copy waits for a retry with nothing changed.
 */
export function settleSpaceCopy(copy: NotesSpaceCopy, token: number, outcome: SpaceCopyOutcome<string>): NotesSpaceCopy {
  if (copy.phase !== "copying" || copy.token !== token) return copy;
  const { busyOffer, subject } = copy;
  if (!outcome.ok) {
    return { phase: "copyFailed", token, busyOffer, subject, failure: outcome.failure, retryable: outcome.retryable };
  }
  return { phase: "trashing", token, busyOffer, subject, copyId: outcome.value };
}

/** Retries sending the original to Trash after the copy landed; any other phase stays as it is. */
export function retrySpaceCopyTrash(copy: NotesSpaceCopy): NotesSpaceCopy {
  if (copy.phase !== "trashFailed" || !copy.retryable) return copy;
  const { token, busyOffer, subject, copyId } = copy;
  return { phase: "trashing", token, busyOffer, subject, copyId };
}

/** Lands the Trash outcome: copied when the original is in Trash, or a retry that keeps the copy when it is not. */
export function settleSpaceCopyTrash(copy: NotesSpaceCopy, token: number, outcome: SpaceCopyOutcome<void>): NotesSpaceCopy {
  if (copy.phase !== "trashing" || copy.token !== token) return copy;
  const { busyOffer, subject, copyId } = copy;
  if (outcome.ok) return { phase: "copied", token, subject, copyId };
  return { phase: "trashFailed", token, busyOffer, subject, copyId, failure: outcome.failure, retryable: outcome.retryable };
}

/** Closes a refusal, a confirmation, a failure, or the success notice; a running step keeps going. */
export function dismissSpaceCopy(copy: NotesSpaceCopy): NotesSpaceCopy {
  switch (copy.phase) {
    case "refused":
    case "confirming":
    case "copyFailed":
    case "trashFailed":
    case "copied":
      return IDLE_SPACE_COPY;
    case "idle":
    case "checking":
    case "copying":
    case "trashing":
      return copy;
  }
}

/** Drops the notice about a turned-away move while the flow it waited on keeps its phase. */
export function dismissSpaceCopyBusyOffer(copy: NotesSpaceCopy): NotesSpaceCopy {
  return isSpaceCopyBusy(copy) && copy.busyOffer ? { ...copy, busyOffer: false } : copy;
}
