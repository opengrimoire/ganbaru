import { describe, expect, it } from "vitest";
import {
  parseChatConversationPeople,
  parseChatCustomAgentRemoval,
  parseChatDirectConversationPage,
  parseChatDeviceProviderStatus,
  parseChatMessageReference,
  parseChatReplyThreadPage,
  parseChatReviewQueue,
  parseChatSecretRequests,
  parseChatWorkAssignment,
} from "./organizational";

const TIMESTAMP = "2026-08-05T16:00:00.000Z";
const REVIEW_TIME = "2026-08-05T17:30:00.000Z";

function assignmentWire(overrides: Record<string, unknown>): Record<string, unknown> {
  return {
    id: "assignment:review",
    replyThreadId: "reply-thread:review",
    agent: {
      id: "participant:atlas",
      kind: "ai_agent",
      displayName: "Atlas",
      avatar: { schemaVersion: 1, value: {} },
      revision: 1,
      archivedAt: null,
    },
    triggeringMessageItemId: "item:root",
    previousAssignmentId: null,
    state: "completed",
    stateReason: null,
    revision: 3,
    settledAt: REVIEW_TIME,
    createdAt: TIMESTAMP,
    updatedAt: REVIEW_TIME,
    review: null,
    delegation: null,
    modelSelection: { providerManagedModel: true, modelId: null, modelOptions: [] },
    instructions: "",
    modelLabel: null,
    latestRunProviderThreadId: null,
    ...overrides,
  };
}

const acceptedReview = {
  outcome: "accepted",
  reviewedAt: REVIEW_TIME,
  reviewedByParticipantId: "participant:local",
};

describe("parseChatWorkAssignment", () => {
  it("reads the review recorded on completed work", () => {
    for (const outcome of ["accepted", "changes_requested"]) {
      const parsed = parseChatWorkAssignment(assignmentWire({ review: { ...acceptedReview, outcome } }));

      expect(parsed.review).toEqual({ ...acceptedReview, outcome });
    }
  });

  it("reads work without a review", () => {
    expect(parseChatWorkAssignment(assignmentWire({ state: "ready_for_review", settledAt: null })).review).toBeNull();
  });

  it("refuses a review on work that is not completed", () => {
    for (const state of ["ready_for_review", "working", "failed", "cancelled"]) {
      expect(() => parseChatWorkAssignment(assignmentWire({ state, review: acceptedReview })))
        .toThrow("Chat work assignment.review is only valid on completed work");
    }
  });

  it("refuses an unknown outcome or a partial review", () => {
    expect(() => parseChatWorkAssignment(assignmentWire({ review: { ...acceptedReview, outcome: "ignored" } })))
      .toThrow("Chat work assignment.review.outcome");
    expect(() => parseChatWorkAssignment(assignmentWire({ review: { ...acceptedReview, reviewedAt: null } })))
      .toThrow("Chat work assignment.review.reviewedAt");
    expect(() => parseChatWorkAssignment(assignmentWire({ review: { outcome: "accepted" } })))
      .toThrow("Chat work assignment.review.reviewedAt");
  });

  it("refuses work that omits the review field", () => {
    const wire = assignmentWire({});
    delete wire.review;

    expect(() => parseChatWorkAssignment(wire)).toThrow("Chat work assignment.review");
  });
});

const delegationWire = {
  parentAssignmentId: "assignment:parent",
  parentReplyThreadId: "reply-thread:parent",
  depth: 1,
  objective: "Check the build",
  expectedResult: "A short report",
};

describe("delegated work reads", () => {
  it("reads where delegated work came from, with or without the parent thread", () => {
    expect(parseChatWorkAssignment(assignmentWire({ delegation: delegationWire })).delegation).toEqual(delegationWire);
    expect(parseChatWorkAssignment(assignmentWire({
      delegation: { ...delegationWire, parentReplyThreadId: null, depth: 2 },
    })).delegation?.parentReplyThreadId).toBeNull();
  });

  it("refuses a delegation outside the depth limit or without its expected result", () => {
    for (const depth of [0, 3]) {
      expect(() => parseChatWorkAssignment(assignmentWire({ delegation: { ...delegationWire, depth } })))
        .toThrow("Chat work assignment.delegation.depth must be between 1 and 2");
    }
    expect(() => parseChatWorkAssignment(assignmentWire({ delegation: { ...delegationWire, expectedResult: null } })))
      .toThrow("Chat work assignment.delegation.expectedResult");
  });

  it("reads the delegated children of a reply thread page and refuses unknown states", () => {
    const participant = assignmentWire({}).agent;
    const child = {
      assignmentId: "assignment:child",
      parentAssignmentId: "assignment:review",
      replyThreadId: "reply-thread:child",
      agent: participant,
      objective: "Check the build",
      state: "waiting_for_answer",
      stateReason: null,
      createdAt: TIMESTAMP,
    };
    const message = {
      itemId: "item:root",
      conversationId: "conversation:general",
      replyThreadId: null,
      revisionId: "revision:root",
      revision: 1,
      author: participant,
      authorLabelSnapshot: "Atlas",
      sharedAuthor: null,
      normalizedMarkdown: "Root",
      richContent: { schemaVersion: 1, value: {} },
      attachmentIds: [],
      references: [],
      replyThread: null,
      orderKey: "c001",
      awaitingDelivery: false,
      reactions: [],
      referenceTargets: [],
      editedAt: null,
      deletedAt: null,
      createdAt: TIMESTAMP,
    };
    const pageWire = (delegatedChildren: unknown[]) => ({
      thread: {
        id: "reply-thread:review",
        replyCount: 0,
        lastActivityAt: TIMESTAMP,
        participants: [participant],
        unread: false,
        unseenFailure: false,
        workState: "working",
      },
      rootMessage: message,
      replies: [],
      assignment: null,
      agentRuns: [],
      delegatedChildren,
      previousCursor: null,
      revision: 1,
    });

    expect(parseChatReplyThreadPage(pageWire([child])).delegatedChildren).toEqual([child]);
    const sharedAuthor = {
      participantId: "person:bob",
      displayName: "Bob",
      publishedName: null,
      fullName: "Bob Lee",
      kind: "published_agent",
      personKey: "key-bob",
      hue: 359,
      ownerName: "Bob",
      isSelf: false,
      standing: "left",
    };
    const withAuthor = (author: unknown) => ({ ...pageWire([]), rootMessage: { ...message, sharedAuthor: author } });
    expect(parseChatReplyThreadPage(withAuthor(sharedAuthor)).rootMessage.sharedAuthor).toEqual(sharedAuthor);
    expect(() => parseChatReplyThreadPage(withAuthor({ ...sharedAuthor, hue: 360 })))
      .toThrow("sharedAuthor.hue");
    expect(() => parseChatReplyThreadPage(withAuthor({ ...sharedAuthor, standing: "owner" })))
      .toThrow("sharedAuthor.standing");
    expect(() => parseChatReplyThreadPage(withAuthor({ ...sharedAuthor, isSelf: undefined })))
      .toThrow("sharedAuthor.isSelf");
    expect(() => parseChatReplyThreadPage(pageWire([{ ...child, state: "paused" }])))
      .toThrow("Chat reply thread page.delegatedChildren[0].state");
    expect(() => parseChatReplyThreadPage({ ...pageWire([]), delegatedChildren: undefined }))
      .toThrow("Chat reply thread page.delegatedChildren");
    const withTargets = (targets: unknown) => ({ ...pageWire([]), rootMessage: { ...message, referenceTargets: targets } });
    const targets = [{ referenceId: "reference:a", title: "general" }, { referenceId: "reference:b", title: null }];
    expect(parseChatReplyThreadPage(withTargets(targets)).rootMessage.referenceTargets).toEqual(targets);
    expect(() => parseChatReplyThreadPage(withTargets([{ referenceId: "reference:a", title: 3 }])))
      .toThrow("referenceTargets[0].title");
    expect(() => parseChatReplyThreadPage(withTargets(undefined))).toThrow("referenceTargets");
  });
});

describe("parseChatSecretRequests", () => {
  const request = {
    id: "0a1b2c",
    assignmentId: "assignment:review",
    label: "API token",
    purpose: "Deploy the preview",
    createdAt: TIMESTAMP,
    expiresAt: REVIEW_TIME,
  };

  it("reads open secret requests", () => {
    expect(parseChatSecretRequests([request])).toEqual([request]);
  });

  it("refuses a request that expires before it was made or misses its label", () => {
    expect(() => parseChatSecretRequests([{ ...request, expiresAt: TIMESTAMP }]))
      .toThrow("Chat secret requests[0].expiresAt must be after createdAt");
    expect(() => parseChatSecretRequests([{ ...request, label: 7 }])).toThrow("Chat secret requests[0].label");
  });
});

describe("parseChatReviewQueue", () => {
  const review = {
    assignmentId: "assignment:review",
    revision: 7,
    kind: "review",
    projectId: "project:alpha",
    projectName: "Alpha",
    projectPicture: {
      color: 4,
      iconName: "rocket",
      iconShown: true,
      image: { path: "project-icons/alpha.png", centerX: 2500, centerY: 5000, zoom: 20000, shown: false },
    },
    channelId: "channel:general",
    channelName: "general",
    replyThreadId: "reply-thread:review",
    agentParticipantId: "participant:atlas",
    agentDisplayName: "Atlas",
    stateReason: null,
    changedFileCount: 3,
    executedHere: true,
    updatedAt: TIMESTAMP,
  };
  const failure = { ...review, assignmentId: "assignment:failure", kind: "failure", stateReason: "Provider exited", executedHere: false };

  it("reads every kind and a truncated queue whose total counts past the cap", () => {
    const items = ["answer", "approval", "review", "failure"].map((kind) => ({ ...review, assignmentId: `assignment:${kind}`, kind }));
    expect(parseChatReviewQueue({ items, total: 4, failureCount: 0, truncated: false }).items.map((entry) => entry.kind))
      .toEqual(["answer", "approval", "review", "failure"]);
    expect(parseChatReviewQueue({ items: [review, failure], total: 201, failureCount: 7, truncated: true })).toEqual({
      items: [review, failure],
      total: 201,
      failureCount: 7,
      truncated: true,
    });
  });

  it("reads a queue from a native build that sends no project picture as one without a picture", () => {
    const { projectPicture: _picture, ...older } = review;
    expect(parseChatReviewQueue({ items: [older], total: 1, failureCount: 0, truncated: false }).items[0]!.projectPicture)
      .toEqual({ color: null, iconName: null, iconShown: false, image: null });
    expect(() => parseChatReviewQueue({ items: [{ ...review, projectPicture: { ...review.projectPicture, iconShown: "yes" } }], total: 1, failureCount: 0, truncated: false }))
      .toThrow("iconShown");
  });

  it("refuses unknown kinds, negative counts, and missing ids", () => {
    expect(() => parseChatReviewQueue({ items: [{ ...review, kind: "working" }], total: 1, failureCount: 0, truncated: false })).toThrow();
    expect(() => parseChatReviewQueue({ items: [], total: -1, failureCount: 0, truncated: false })).toThrow();
    expect(() => parseChatReviewQueue({ items: [{ ...review, changedFileCount: -1 }], total: 1, failureCount: 0, truncated: false })).toThrow();
    expect(() => parseChatReviewQueue({ items: [{ ...review, assignmentId: undefined }], total: 1, failureCount: 0, truncated: false })).toThrow();
    expect(() => parseChatReviewQueue({ items: [{ ...review, replyThreadId: "" }], total: 1, failureCount: 0, truncated: false })).toThrow();
  });

  it("refuses a total below the item count or a truncated flag that disagrees with it", () => {
    expect(() => parseChatReviewQueue({ items: [review, failure], total: 1, failureCount: 0, truncated: false })).toThrow();
    expect(() => parseChatReviewQueue({ items: [review], total: 1, failureCount: 0, truncated: true })).toThrow();
    expect(() => parseChatReviewQueue({ items: [review], total: 5, failureCount: 0, truncated: false })).toThrow();
    expect(() => parseChatReviewQueue({ items: [review], total: 1 })).toThrow();
    expect(() => parseChatReviewQueue({ items: [review], total: 1, truncated: false })).toThrow("failureCount");
    expect(() => parseChatReviewQueue({ items: [review], total: 1, failureCount: 2, truncated: false }))
      .toThrow("failureCount exceeds the total");
  });
});

describe("parseChatCustomAgentRemoval", () => {
  const agentWire = {
    participant: {
      id: "agent:0123456789abcdef0123456789abcdef",
      kind: "ai_agent",
      displayName: "Reviewer",
      avatar: { schemaVersion: 1, value: {} },
      revision: 2,
      archivedAt: TIMESTAMP,
    },
    providerFamilyId: "claude",
    agentKind: "custom",
    localProviderInstanceId: null,
    configurationState: "healthy",
    latestPolicy: null,
    channelCount: 0,
    activeAssignmentCount: 0,
    hiddenAt: TIMESTAMP,
  };

  it("reads a deletion without an agent", () => {
    expect(parseChatCustomAgentRemoval({ kind: "deleted" })).toEqual({ kind: "deleted" });
  });

  it("reads an archived removal with the hidden agent", () => {
    const removal = parseChatCustomAgentRemoval({ kind: "archived", agent: agentWire });
    expect(removal.kind).toBe("archived");
    expect(removal.kind === "archived" && removal.agent.hiddenAt).toBe(TIMESTAMP);
  });

  it("refuses an unknown kind and an archived removal without its agent", () => {
    expect(() => parseChatCustomAgentRemoval({ kind: "purged" })).toThrow();
    expect(() => parseChatCustomAgentRemoval({ kind: "archived" })).toThrow();
    expect(() => parseChatCustomAgentRemoval(null)).toThrow();
  });
});

describe("parseChatDeviceProviderStatus", () => {
  const statusWire = {
    deviceId: "device:desk",
    available: true,
    models: [{
      id: "gpt-5",
      displayName: "GPT-5",
      description: null,
      contextLimit: null,
      availability: "available",
      capabilities: [],
      options: [],
    }],
    modelsPartial: true,
    usageLimits: null,
  };

  it("reads the status an enrolled desktop shares", () => {
    const status = parseChatDeviceProviderStatus(statusWire);
    expect(status.deviceId).toBe("device:desk");
    expect(status.available).toBe(true);
    expect(status.modelsPartial).toBe(true);
    expect(status.models.map((model) => model.displayName)).toEqual(["GPT-5"]);
    expect(status.usageLimits).toBeNull();
  });

  it("refuses a status without its availability or with a malformed model", () => {
    expect(() => parseChatDeviceProviderStatus({ ...statusWire, available: "yes" })).toThrow();
    expect(() => parseChatDeviceProviderStatus({ ...statusWire, models: [{ id: "gpt-5" }] })).toThrow();
    expect(() => parseChatDeviceProviderStatus({ ...statusWire, deviceId: "" })).toThrow();
  });
});

describe("parseChatDirectConversationPage", () => {
  const pageWire = { conversationId: "conversation:direct", messages: [], previousCursor: null, revision: 2 };

  it("reads whether this person may post, so the view says why before anyone types", () => {
    expect(parseChatDirectConversationPage({ ...pageWire, posting: "allowed" }).posting).toBe("allowed");
    expect(parseChatDirectConversationPage({ ...pageWire, posting: "read_only" }).posting).toBe("read_only");
  });

  it("refuses a page without a known posting standing", () => {
    expect(() => parseChatDirectConversationPage(pageWire)).toThrow();
    expect(() => parseChatDirectConversationPage({ ...pageWire, posting: "maybe" })).toThrow();
  });
});

describe("parseChatMessageReference", () => {
  const metadata = {
    referenceId: "reference:1",
    labelSnapshot: "Plan",
    startOffset: 0,
    endOffset: 5,
    plainTextProjection: "#Plan",
  };

  it("reads task and Notes page links with their target ids", () => {
    expect(parseChatMessageReference({ kind: "task", metadata, taskId: "task:1" }))
      .toEqual({ kind: "task", metadata, taskId: "task:1" });
    expect(parseChatMessageReference({ kind: "notesPage", metadata, pageId: "page:1" }))
      .toEqual({ kind: "notesPage", metadata, pageId: "page:1" });
  });

  it("refuses a task or page link without its target id", () => {
    expect(() => parseChatMessageReference({ kind: "task", metadata, pageId: "page:1" })).toThrow();
    expect(() => parseChatMessageReference({ kind: "notesPage", metadata, pageId: "" })).toThrow();
  });
});

describe("Chat conversation people", () => {
  it("reads each person's key and hue and leaves them null when unknown", () => {
    expect(parseChatConversationPeople([
      { participantId: "person:me", displayName: null, publishedName: null, fullName: null, personKey: null, hue: null, isSelf: true },
      { participantId: "person:ana", displayName: "Ana", publishedName: "Ana R", fullName: "Ana Ruiz", personKey: "key-ana", hue: 210, isSelf: false },
    ])).toEqual([
      { participantId: "person:me", displayName: null, publishedName: null, fullName: null, personKey: null, hue: null, isSelf: true },
      { participantId: "person:ana", displayName: "Ana", publishedName: "Ana R", fullName: "Ana Ruiz", personKey: "key-ana", hue: 210, isSelf: false },
    ]);
  });

  it("refuses a hue outside the color wheel", () => {
    expect(() => parseChatConversationPeople([
      { participantId: "person:ana", displayName: "Ana", publishedName: "Ana R", fullName: "Ana Ruiz", personKey: "key-ana", hue: 360, isSelf: false },
    ])).toThrow();
  });
});
