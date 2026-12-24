import { describe, expect, it } from "vitest";
import type { NotesMoveSpaces } from "$lib/api/notes/knowledge";
import type { NotesFailure } from "$lib/notes/failure";
import {
  beginSpaceCopyCheck,
  dismissSpaceCopy,
  dismissSpaceCopyBusyOffer,
  endSpaceCopyCheck,
  IDLE_SPACE_COPY,
  isSpaceCopyBusy,
  refuseSpaceCopyBlock,
  retrySpaceCopyTrash,
  settleSpaceCopy,
  settleSpaceCopyCheck,
  settleSpaceCopyTrash,
  startSpaceCopy,
  type NotesSpaceCopy,
  type NotesSpaceCopySubject,
} from "./space-copy";

const failure: NotesFailure = { message: "failed", detail: "detail" };

function spaces(overrides: Partial<NotesMoveSpaces> = {}): NotesMoveSpaces {
  return {
    from: [{ kind: "notes_page", rootKey: "root" }],
    to: [],
    leaving: { title: "Team", otherPeople: 2 },
    entering: null,
    verdict: "allowed",
    sharedSubpages: [],
    ...overrides,
  };
}

function subject(pageId = "page", overrides: Partial<NotesMoveSpaces> = {}): NotesSpaceCopySubject {
  return {
    pageId,
    title: "Plan",
    destination: { parent: { type: "page_id", page_id: "target" }, folder_id: null },
    projectId: "project",
    spaces: spaces(overrides),
  };
}

function confirming(token = 1, pageSubject = subject()): NotesSpaceCopy {
  return settleSpaceCopyCheck(beginSpaceCopyCheck(IDLE_SPACE_COPY, token), token, pageSubject);
}

describe("space copy flow", () => {
  it("confirms, copies, sends the original to Trash, and ends on where the copy landed", () => {
    const copying = startSpaceCopy(confirming());
    expect(copying.phase).toBe("copying");
    const trashing = settleSpaceCopy(copying, 1, { ok: true, value: "copy" });
    expect(trashing).toMatchObject({ phase: "trashing", token: 1, copyId: "copy" });
    const copied = settleSpaceCopyTrash(trashing, 1, { ok: true, value: undefined });
    expect(copied).toEqual({ phase: "copied", token: 1, subject: subject(), copyId: "copy" });
    expect(dismissSpaceCopy(copied)).toBe(IDLE_SPACE_COPY);
  });

  it("refuses the copy when access does not allow it, naming the page", () => {
    const refused = confirming(1, subject("page", { verdict: "notPermitted" }));
    expect(refused).toEqual({
      phase: "refused",
      token: 1,
      title: "Plan",
      projectId: "project",
      refusal: { reason: "notPermitted" },
    });
    expect(startSpaceCopy(refused)).toBe(refused);
  });

  it("refuses a page with subpages shared on their own and names them", () => {
    const refused = confirming(1, subject("page", {
      verdict: "sharedSubpages",
      sharedSubpages: [{ pageId: "a", title: "Budget" }, { pageId: "b", title: null }],
    }));
    expect(refused).toMatchObject({ phase: "refused", refusal: { reason: "sharedSubpages", subpageTitles: ["Budget", null] } });
  });

  it("never lets a second offer replace a flow waiting on confirmation or in flight", () => {
    const waiting = confirming(1);
    const turnedAway = beginSpaceCopyCheck(waiting, 2);
    expect(turnedAway).toMatchObject({ phase: "confirming", token: 1, busyOffer: true });
    expect(settleSpaceCopyCheck(turnedAway, 2, subject("other"))).toBe(turnedAway);

    const copying = startSpaceCopy(turnedAway);
    const blocked = refuseSpaceCopyBlock(copying, 3, "project", { reason: "blockAcrossSpaces" });
    expect(blocked).toMatchObject({ phase: "copying", token: 1, busyOffer: true });
    expect(dismissSpaceCopy(blocked)).toBe(blocked);
    expect(dismissSpaceCopyBusyOffer(blocked)).toMatchObject({ phase: "copying", busyOffer: false });
  });

  it("ignores late answers for another token", () => {
    const copying = startSpaceCopy(confirming(1));
    expect(settleSpaceCopy(copying, 2, { ok: true, value: "copy" })).toBe(copying);
    const trashing = settleSpaceCopy(copying, 1, { ok: true, value: "copy" });
    expect(settleSpaceCopyTrash(trashing, 2, { ok: true, value: undefined })).toBe(trashing);
  });

  it("waits for a retry after a failed copy only when a retry can change it", () => {
    const copying = startSpaceCopy(confirming());
    const retryable = settleSpaceCopy(copying, 1, { ok: false, failure, retryable: true });
    expect(retryable).toMatchObject({ phase: "copyFailed", failure, retryable: true });
    expect(startSpaceCopy(retryable).phase).toBe("copying");

    const permanent = settleSpaceCopy(copying, 1, { ok: false, failure, retryable: false });
    expect(startSpaceCopy(permanent)).toBe(permanent);
    expect(dismissSpaceCopy(permanent)).toBe(IDLE_SPACE_COPY);
  });

  it("keeps the copy and retries only the Trash step after the original could not be trashed", () => {
    const trashing = settleSpaceCopy(startSpaceCopy(confirming()), 1, { ok: true, value: "copy" });
    const failed = settleSpaceCopyTrash(trashing, 1, { ok: false, failure, retryable: true });
    expect(failed).toMatchObject({ phase: "trashFailed", copyId: "copy" });
    expect(startSpaceCopy(failed)).toBe(failed);
    expect(retrySpaceCopyTrash(failed)).toMatchObject({ phase: "trashing", copyId: "copy" });

    const permanent = settleSpaceCopyTrash(trashing, 1, { ok: false, failure, retryable: false });
    expect(retrySpaceCopyTrash(permanent)).toBe(permanent);
  });

  it("treats only running or waiting phases as busy", () => {
    expect(isSpaceCopyBusy(IDLE_SPACE_COPY)).toBe(false);
    expect(isSpaceCopyBusy(confirming())).toBe(true);
    const refused = refuseSpaceCopyBlock(IDLE_SPACE_COPY, 1, null, { reason: "checkFailed", failure });
    expect(isSpaceCopyBusy(refused)).toBe(false);
    expect(beginSpaceCopyCheck(refused, 2)).toEqual({ phase: "checking", token: 2, busyOffer: false });
  });

  it("ends only its own check", () => {
    const checking = beginSpaceCopyCheck(IDLE_SPACE_COPY, 1);
    expect(endSpaceCopyCheck(checking, 2)).toBe(checking);
    expect(endSpaceCopyCheck(checking, 1)).toBe(IDLE_SPACE_COPY);
  });
});
