import { describe, expect, it } from "vitest";
import type { SharedScope } from "$lib/api/collaboration";
import { indexSharedScopes } from "$lib/components/sharing/shared-scopes-model";
import type { NotesFailure } from "$lib/notes/failure";
import {
  confirmSpaceCopy,
  IDLE_SPACE_COPY,
  retrySpaceCopyTrash,
  settleSpaceCopy,
  settleSpaceCopyTrash,
  spaceCopyAudience,
  startSpaceCopy,
} from "./space-copy";

const destination = { parent: { type: "page_id" as const, page_id: "target" }, folder_id: null };
const spaces = { from: [{ kind: "notes_page" as const, rootKey: "root" }], to: [] };
const failure: NotesFailure = { message: "failed", detail: "detail" };

function sharedRoot(rootKey: string, title: string | null, otherPeople: number): SharedScope {
  return {
    kind: "notes_page",
    rootKey,
    sharing: "shared",
    isOwner: true,
    ownStatus: "active",
    ownCapabilities: ["comment", "edit_notes"],
    otherPeople,
    title,
    heldWithoutParent: false,
    contextTitle: null,
  };
}

describe("space copy flow", () => {
  it("copies, then sends the original to Trash, and ends idle", () => {
    const confirming = confirmSpaceCopy(1, "page", "Plan", destination, spaces);
    const copying = startSpaceCopy(confirming);
    expect(copying.phase).toBe("copying");
    const trashing = settleSpaceCopy(copying, 1, { ok: true, value: "copy" });
    expect(trashing).toEqual({ phase: "trashing", token: 1, pageId: "page", title: "Plan", copyId: "copy" });
    expect(settleSpaceCopyTrash(trashing, 1, { ok: true, value: undefined })).toBe(IDLE_SPACE_COPY);
  });

  it("keeps a failed copy for a retry with nothing changed", () => {
    const copying = startSpaceCopy(confirmSpaceCopy(1, "page", "Plan", destination, spaces));
    const failed = settleSpaceCopy(copying, 1, { ok: false, failure });
    expect(failed).toMatchObject({ phase: "copyFailed", pageId: "page", destination, failure });
    expect(startSpaceCopy(failed).phase).toBe("copying");
  });

  it("keeps the copy when the original cannot go to Trash and retries only the Trash step", () => {
    const trashing = settleSpaceCopy(startSpaceCopy(confirmSpaceCopy(1, "page", "Plan", destination, spaces)), 1, {
      ok: true,
      value: "copy",
    });
    const failed = settleSpaceCopyTrash(trashing, 1, { ok: false, failure });
    expect(failed).toMatchObject({ phase: "trashFailed", copyId: "copy", failure });
    expect(startSpaceCopy(failed)).toBe(failed);
    expect(retrySpaceCopyTrash(failed)).toEqual(trashing);
  });

  it("drops an answer from an older flow", () => {
    const copying = startSpaceCopy(confirmSpaceCopy(2, "page", "Plan", destination, spaces));
    expect(settleSpaceCopy(copying, 1, { ok: true, value: "copy" })).toBe(copying);
    expect(settleSpaceCopy(IDLE_SPACE_COPY, 2, { ok: true, value: "copy" })).toBe(IDLE_SPACE_COPY);
    expect(settleSpaceCopyTrash(copying, 2, { ok: true, value: undefined })).toBe(copying);
  });
});

describe("space copy audience", () => {
  it("names the shared space left and the personal space entered", () => {
    const index = indexSharedScopes([sharedRoot("root", "Team plans", 3)]);
    expect(spaceCopyAudience(index, spaces)).toEqual({
      leaving: { kind: "shared", title: "Team plans", otherPeople: 3 },
      entering: { kind: "personal" },
    });
  });

  it("keeps a space the person does not hold as shared without a name", () => {
    const index = indexSharedScopes([]);
    expect(spaceCopyAudience(index, { from: [], to: [{ kind: "project", rootKey: "p" }] })).toEqual({
      leaving: { kind: "personal" },
      entering: { kind: "shared", title: null, otherPeople: 0 },
    });
  });
});
