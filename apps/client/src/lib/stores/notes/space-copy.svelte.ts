import {
  getNotesBlockMoveCrossesSpaces,
  getNotesPageMoveSpaces,
  type NotesMoveSpaceSummary,
  type NotesMoveSpaces,
} from "$lib/api/notes/knowledge";
import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
import { translate as t } from "$lib/i18n/translator.svelte";
import { notesFailure } from "$lib/notes/failure";
import {
  beginSpaceCopyCheck,
  dismissSpaceCopy,
  dismissSpaceCopyBusyOffer,
  IDLE_SPACE_COPY,
  refuseSpaceCopyBlock,
  retrySpaceCopyTrash,
  settleSpaceCopy,
  settleSpaceCopyCheck,
  settleSpaceCopyTrash,
  startSpaceCopy,
  type NotesSpaceCopy,
  type NotesSpaceCopySubject,
} from "$lib/notes/navigation/space-copy";
import { notesFailureRetryable } from "$lib/notes/refusals";
import type { NotesMovePageRequest } from "$lib/notes/types";

/** The Notes session work a copy across spaces runs through, bound by the session that offered it. */
export interface NotesSpaceCopyActions {
  /** Copies the page with its subpages to the destination and returns the copy's id. */
  copy: (pageId: string, destination: NotesMovePageRequest) => Promise<string>;
  trash: (pageId: string) => Promise<void>;
  select: (pageId: string) => Promise<void>;
  /** The project open in the session now. */
  readProjectId: () => string | null;
}

/** A page move the guard would refuse across spaces, offered as a copy. */
export interface NotesSpaceCopyPageOffer {
  pageId: string;
  title: string;
  destination: NotesMovePageRequest;
  actions: NotesSpaceCopyActions;
}

/** A block move into another page, which is a page move when the block is a child page. */
export interface NotesSpaceCopyBlockOffer {
  blockId: string;
  pageId: string;
  /** The child page's title when the block is a child page, null for any other block. */
  childPageTitle: string | null;
  actions: NotesSpaceCopyActions;
}

/** Whether the move stays in its space for the caller to run, or the copy flow took it over. */
export type NotesSpaceCopyOfferResult = "stays" | "handled";

let flow = $state.raw<NotesSpaceCopy>(IDLE_SPACE_COPY);
let nextToken = 0;
/** The session work of the flow in `flow`; only one flow runs at a time, so one binding is enough. */
let flowActions: NotesSpaceCopyActions | null = null;

function spaceName(summary: NotesMoveSpaceSummary): string {
  return summary.title?.trim() || t("notes.spaceCopyUnnamedSpace");
}

/** The confirmation text, read from the same answer that judged the copy, so it never waits on another list. */
export function notesSpaceCopyMessage(spaces: NotesMoveSpaces): string {
  const entering = spaces.entering
    ? t("notes.spaceCopyEnteringShared", spaceName(spaces.entering), spaces.entering.otherPeople)
    : t("notes.spaceCopyEnteringPersonal");
  const leaving = spaces.leaving && spaces.leaving.otherPeople > 0
    ? t("notes.spaceCopyLeaving", spaceName(spaces.leaving), spaces.leaving.otherPeople)
    : null;
  return t("notes.spaceCopyMessage", entering, leaving);
}

/** Where the copy now lives, for the notice after it landed. */
export function notesSpaceCopyDoneMessage(subject: NotesSpaceCopySubject): string {
  const entering = subject.spaces.entering;
  return entering
    ? t("notes.spaceCopyCopied", subject.title, spaceName(entering))
    : t("notes.spaceCopyCopiedPersonal", subject.title);
}

/**
 * Offers a copy for a page move that crosses into another space. Resolves "stays" when the move does not cross, so
 * the caller moves the page itself; otherwise the flow shows a confirmation, a refusal, or the notice that another
 * copy is still running. A space that cannot be confirmed rejects, so the move fails closed.
 */
export async function offerNotesPageSpaceCopy(offer: NotesSpaceCopyPageOffer): Promise<NotesSpaceCopyOfferResult> {
  const spaces = await getNotesPageMoveSpaces(offer.pageId, offer.destination);
  if (spaces === null) return "stays";
  const token = ++nextToken;
  flow = beginSpaceCopyCheck(flow, token);
  if (flow.phase !== "checking" || flow.token !== token) return "handled";
  flowActions = offer.actions;
  const subject: NotesSpaceCopySubject = {
    pageId: offer.pageId,
    title: offer.title,
    destination: offer.destination,
    projectId: offer.actions.readProjectId(),
    spaces,
  };
  flow = settleSpaceCopyCheck(flow, token, subject);
  if (flow.phase === "confirming") void confirmSpaceCopy(token, subject);
  return "handled";
}

/**
 * Checks a block move into another page before it is queued, since a refused queued move would leave the editor
 * waiting on a save that can never land. A child page goes through the page copy offer; any other block crossing
 * into another space is refused with a notice. A check that fails keeps the block where it is and says so, since a
 * queued move the guard refuses would hold a save that can never land.
 */
export async function offerNotesBlockSpaceMove(offer: NotesSpaceCopyBlockOffer): Promise<NotesSpaceCopyOfferResult> {
  try {
    return await checkBlockSpaceMove(offer);
  } catch (error: unknown) {
    flow = refuseSpaceCopyBlock(flow, ++nextToken, offer.actions.readProjectId(), {
      reason: "checkFailed",
      failure: notesFailure(error, t("notes.spaceCopyCheckFailed")),
    });
    return "handled";
  }
}

async function checkBlockSpaceMove(offer: NotesSpaceCopyBlockOffer): Promise<NotesSpaceCopyOfferResult> {
  if (offer.childPageTitle !== null) {
    return offerNotesPageSpaceCopy({
      pageId: offer.blockId,
      title: offer.childPageTitle,
      destination: { parent: { type: "page_id", page_id: offer.pageId }, folder_id: null },
      actions: offer.actions,
    });
  }
  if (!(await getNotesBlockMoveCrossesSpaces(offer.blockId, offer.pageId))) return "stays";
  flow = refuseSpaceCopyBlock(flow, ++nextToken, offer.actions.readProjectId(), { reason: "blockAcrossSpaces" });
  return "handled";
}

async function confirmSpaceCopy(token: number, subject: NotesSpaceCopySubject): Promise<void> {
  const confirmed = await requestConfirmation({
    title: t("notes.spaceCopyTitle", subject.title),
    message: notesSpaceCopyMessage(subject.spaces),
    confirmLabel: t("notes.spaceCopyConfirm"),
  });
  if (flow.phase !== "confirming" || flow.token !== token) return;
  if (!confirmed) {
    flow = dismissSpaceCopy(flow);
    return;
  }
  await runCopy();
}

/** Copies the page, selects the copy while its project is still open, then sends the original to Trash. */
async function runCopy(): Promise<void> {
  const started = startSpaceCopy(flow);
  const actions = flowActions;
  if (started.phase !== "copying" || !actions) return;
  flow = started;
  const { token, subject } = started;
  let copyId: string;
  try {
    copyId = await actions.copy(subject.pageId, subject.destination);
  } catch (error: unknown) {
    flow = settleSpaceCopy(flow, token, {
      ok: false,
      failure: notesFailure(error, t("notes.spaceCopyFailed")),
      retryable: notesFailureRetryable(error),
    });
    return;
  }
  flow = settleSpaceCopy(flow, token, { ok: true, value: copyId });
  if (actions.readProjectId() === subject.projectId) {
    try {
      await actions.select(copyId);
    } catch (error: unknown) {
      console.error("select Notes copy across spaces failed", error);
    }
  }
  await runTrash();
}

async function runTrash(): Promise<void> {
  const trashing = retrySpaceCopyTrash(flow);
  const actions = flowActions;
  const current = trashing.phase === "trashing" ? trashing : flow;
  if (current.phase !== "trashing" || !actions) return;
  flow = current;
  try {
    await actions.trash(current.subject.pageId);
    flow = settleSpaceCopyTrash(flow, current.token, { ok: true, value: undefined });
  } catch (error: unknown) {
    flow = settleSpaceCopyTrash(flow, current.token, {
      ok: false,
      failure: notesFailure(error, t("notes.spaceCopyTrashFailed")),
      retryable: notesFailureRetryable(error),
    });
  }
}

/** The copy across spaces flow the Notes view shows: its phase, and the person's retry and dismiss. */
export function getNotesSpaceCopy() {
  return {
    get flow(): NotesSpaceCopy {
      return flow;
    },
    /** Retries the failed step: the copy when it did not land, otherwise sending the original to Trash. */
    retry: async (): Promise<void> => {
      if (flow.phase === "copyFailed") await runCopy();
      else if (flow.phase === "trashFailed") await runTrash();
    },
    dismiss: (): void => {
      flow = dismissSpaceCopy(flow);
    },
    dismissBusyOffer: (): void => {
      flow = dismissSpaceCopyBusyOffer(flow);
    },
  };
}
