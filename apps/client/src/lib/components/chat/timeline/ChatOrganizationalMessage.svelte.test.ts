// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ChatMessageRead, ChatParticipantRead } from "$lib/chat/contracts";
import { getPreferences } from "$lib/stores/preferences.svelte";
import ChatOrganizationalMessage from "./ChatOrganizationalMessage.svelte";
import { localChatParticipant } from "$lib/chat/agents/local-participant.svelte";

const listChatConversationPeople = vi.hoisted(() => vi.fn());

vi.mock("$lib/api/chat", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat")>(),
  listChatConversationPeople,
}));

vi.mock("$lib/stores/contacts.svelte", () => ({
  getContacts: () => ({
    loaded: true,
    activeContacts: [{ publicKey: "key-bea" }],
    blocked: [],
    requests: [],
    ensureLoaded: async () => undefined,
  }),
}));

localChatParticipant.id = "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC";

const localParticipant: ChatParticipantRead = {
  id: "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC",
  kind: "local_user",
  displayName: "You",
  avatar: { schemaVersion: 1, value: {} },
  revision: 1,
  archivedAt: null,
};

const message: ChatMessageRead = {
  itemId: "message:mention",
  conversationId: "conversation:general",
  replyThreadId: null,
  revisionId: "revision:mention",
  revision: 1,
  author: localParticipant,
  authorLabelSnapshot: "You",
  normalizedMarkdown: "Ask @Atlas now",
  richContent: { schemaVersion: 1, value: {} },
  attachmentIds: [],
  references: [{
    kind: "participant",
    metadata: {
      referenceId: "reference:atlas",
      labelSnapshot: "Atlas",
      startOffset: 4,
      endOffset: 10,
      plainTextProjection: "@Atlas",
    },
    participantId: "participant:atlas",
    participantKind: "ai_agent",
  }],
  replyThread: null,
  orderKey: "c001",
  awaitingDelivery: false,
  reactions: [],
  referenceTargets: [],
  editedAt: null,
  deletedAt: null,
  createdAt: "2026-08-12T20:00:00.000Z",
};

describe("ChatOrganizationalMessage", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
  });

  it("renders structured mentions as identity tags without changing surrounding text", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, { target, props: { message } });
    await tick();

    const copy = target.querySelector<HTMLElement>(".message-copy");
    const mention = copy?.querySelector<HTMLButtonElement>(".mention-trigger");
    expect(mention?.textContent).toBe("@Atlas");
    expect(copy?.querySelector("p")?.textContent).toBe("Ask @Atlas now");

    mention?.click();
    await tick();
    expect(document.body.querySelector(".identity-card")?.textContent).toContain("Atlas");
  });

  it("renders Markdown with references mounted in place and code kept literal", async () => {
    const text = "**See #general** and `@Atlas`\n- @Atlas";
    const channelStart = text.indexOf("#general");
    const mentionStart = text.lastIndexOf("@Atlas");
    const atlas = message.references[0];
    if (atlas?.kind !== "participant") throw new Error("The fixture needs a participant reference.");
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: {
          ...message,
          normalizedMarkdown: text,
          references: [
            {
              kind: "channel",
              channelId: "conversation:general",
              metadata: { referenceId: "reference:general", labelSnapshot: "general", startOffset: channelStart, endOffset: channelStart + 8, plainTextProjection: "#general" },
            },
            { ...atlas, metadata: { ...atlas.metadata, startOffset: mentionStart, endOffset: mentionStart + 6 } },
          ],
        },
      },
    });
    await tick();

    const copy = target.querySelector<HTMLElement>(".message-copy");
    expect(copy?.querySelector("strong .inline-reference")?.textContent).toBe("#general");
    expect(copy?.querySelector("p code")?.textContent).toBe("@Atlas");
    expect(copy?.querySelector("li .mention-trigger")?.textContent).toBe("@Atlas");
    expect(copy?.querySelectorAll(".mention-trigger")).toHaveLength(1);
  });

  it("shows a mention of yourself with your current display name instead of the posted label", async () => {
    const preferences = getPreferences();
    const originalDisplayName = preferences.profileDisplayName;
    preferences.setProfileDisplayName("Victor");
    try {
      target = document.createElement("div");
      document.body.append(target);
      component = mount(ChatOrganizationalMessage, {
        target,
        props: {
          message: {
            ...message,
            normalizedMarkdown: "@You Test",
            references: [{
              kind: "participant",
              metadata: { referenceId: "reference:me", labelSnapshot: "You", startOffset: 0, endOffset: 4, plainTextProjection: "@You" },
              participantId: localParticipant.id,
              participantKind: "local_user",
            }],
          },
        },
      });
      await tick();

      expect(target.querySelector(".message-copy .mention-trigger")?.textContent).toBe("@Victor");
    } finally {
      preferences.setProfileDisplayName(originalDisplayName);
    }
  });

  it("keeps one control per reference when the message refreshes with the same text", async () => {
    const text = "See #general and @Atlas";
    const channelStart = text.indexOf("#general");
    const mentionStart = text.indexOf("@Atlas");
    const atlas = message.references[0];
    if (atlas?.kind !== "participant") throw new Error("The fixture needs a participant reference.");
    const original: ChatMessageRead = {
      ...message,
      normalizedMarkdown: text,
      references: [
        {
          kind: "channel",
          channelId: "conversation:general",
          metadata: { referenceId: "reference:general", labelSnapshot: "general", startOffset: channelStart, endOffset: channelStart + 8, plainTextProjection: "#general" },
        },
        { ...atlas, metadata: { ...atlas.metadata, startOffset: mentionStart, endOffset: mentionStart + 6 } },
      ],
    };
    const props = $state({ message: original });
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, { target, props });
    await tick();

    props.message = structuredClone(original);
    await tick();
    props.message = { ...structuredClone(original), normalizedMarkdown: `${text}!` };
    await tick();

    const copy = target.querySelector<HTMLElement>(".message-copy");
    expect(copy?.querySelectorAll(".inline-reference")).toHaveLength(1);
    expect(copy?.querySelectorAll(".mention-trigger")).toHaveLength(1);
    expect(copy?.querySelector("p")?.textContent).toBe("See #general and @Atlas!");
  });

  it("offers suggested answers as chips and names a delegation outcome's state", async () => {
    const onChooseAnswer = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: { ...message, references: [], normalizedMarkdown: "Which?" },
        answerChoices: ["Keep", "Drop"],
        onChooseAnswer,
      },
    });
    await tick();

    const chips = [...target.querySelectorAll<HTMLButtonElement>("[data-answer-choices] button")];
    expect(chips.map((chip) => chip.textContent)).toEqual(["Keep", "Drop"]);
    chips[1]?.click();
    expect(onChooseAnswer).toHaveBeenCalledWith("Drop");
    await unmount(component);

    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: {
          ...message,
          references: [],
          normalizedMarkdown: "Done",
          richContent: {
            schemaVersion: 1,
            value: {
              type: "agent_update",
              updateKind: "delegation",
              assignmentId: "assignment:parent",
              agentRunId: null,
              payload: { phase: "settled", childAssignmentId: "assignment:child", parentAssignmentId: "assignment:parent", state: "completed" },
            },
          },
        },
        answerChoices: ["Keep"],
      },
    });
    await tick();

    expect(target.querySelector("[data-answer-choices]")).toBeNull();
    expect(target.querySelector("[data-delegation-outcome]")?.textContent).toBe("Completed");
  });

  it("draws a shared author from the verified author, not the row that claims the reader", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: {
          ...message,
          references: [],
          normalizedMarkdown: "Hello",
          authorLabelSnapshot: "Ana",
          sharedAuthor: {
            participantId: "agent:bob",
            displayName: "Atlas",
            publishedName: null,
            fullName: null,
            kind: "published_agent",
            personKey: "key-bob",
            hue: 200,
            ownerName: "Bob",
            isSelf: false,
            standing: "left",
          },
        },
      },
    });
    await tick();

    const header = target.querySelector("header");
    expect(header?.querySelector("strong")?.textContent).toBe("Atlas");
    expect(header?.textContent).toContain("Bob's agent");
    expect(header?.querySelector(".author-left")?.textContent).toContain("Left");
    expect(target.querySelector(".avatar-cell .shared-author-avatar")).not.toBeNull();

    target.querySelector<HTMLButtonElement>(".avatar-cell button")?.click();
    await tick();
    const card = document.body.querySelector(".identity-card");
    expect(card?.textContent).toContain("Bob's agent");
    expect(card?.textContent).not.toContain("Profile settings");
  });

  it("opens another person's card from their avatar and name, with how this device knows them", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: {
          ...message,
          references: [],
          normalizedMarkdown: "Hello",
          authorLabelSnapshot: "Bee",
          sharedAuthor: {
            participantId: "person:bea",
            displayName: "Bee",
            publishedName: "Beatriz",
            fullName: "Beatriz Ruiz",
            kind: "person",
            personKey: "key-bea",
            hue: 120,
            ownerName: null,
            isSelf: false,
            standing: "member",
          },
        },
      },
    });
    await tick();

    target.querySelector<HTMLButtonElement>(".avatar-cell button")?.click();
    await tick();
    const card = document.body.querySelector(".identity-card");
    expect(card?.querySelector("strong")?.textContent).toBe("Bee");
    expect(card?.textContent).toContain("Goes by Beatriz");
    expect(card?.textContent).toContain("Beatriz Ruiz");
    expect(card?.textContent).not.toContain("contacts");
    expect(card?.textContent).not.toContain("Member");

    document.body.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    await tick();
    expect(document.body.querySelector(".identity-card")).toBeNull();
    const name = target.querySelector<HTMLButtonElement>("header .name-trigger");
    expect(name?.textContent).toBe("Bee");
    name?.click();
    await tick();
    expect(document.body.querySelector(".identity-card strong")?.textContent).toBe("Bee");
  });

  it("opens a mentioned person's card with their current standing in the conversation", async () => {
    listChatConversationPeople.mockResolvedValue([
      { participantId: "person:bea", displayName: "Bee", publishedName: "Beatriz", fullName: null, personKey: "key-bea", hue: 120, isSelf: false },
    ]);
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: {
          ...message,
          normalizedMarkdown: "Ask @Bea now",
          references: [{
            kind: "participant",
            metadata: { referenceId: "reference:bea", labelSnapshot: "Bea", startOffset: 4, endOffset: 8, plainTextProjection: "@Bea" },
            participantId: "person:bea",
            participantKind: "human",
          }],
        },
      },
    });
    await tick();

    const mention = target.querySelector<HTMLButtonElement>(".message-copy .mention-trigger");
    expect(mention?.textContent).toBe("@Bea");
    mention?.click();
    await vi.waitFor(() => {
      expect(document.body.querySelector(".identity-card")?.textContent).toContain("Goes by Beatriz");
    });
    expect(listChatConversationPeople).toHaveBeenCalledWith("conversation:general");
    expect(document.body.querySelector(".identity-card strong")?.textContent).toBe("Bee");
  });

  it("marks a reply strip whose thread holds an unseen failure", async () => {
    const thread = {
      id: "reply-thread:failed",
      replyCount: 1,
      lastActivityAt: "2026-08-12T20:05:00.000Z",
      participants: [],
      unread: false,
      unseenFailure: true,
      workState: null,
    } satisfies ChatMessageRead["replyThread"];
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: { message: { ...message, references: [], normalizedMarkdown: "Fix it", replyThread: thread } },
    });
    await tick();

    expect(target.querySelector(".reply-strip [data-chat-thread-failure]")?.getAttribute("aria-label"))
      .toBe("An agent run failed");
    await unmount(component);

    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: { ...message, references: [], normalizedMarkdown: "Fix it", replyThread: { ...thread, unseenFailure: false } },
      },
    });
    await tick();

    expect(target.querySelector(".reply-strip")).not.toBeNull();
    expect(target.querySelector("[data-chat-thread-failure]")).toBeNull();
  });

  it("explains a launch failure in localized text without its raw reason or a Retry it was not given", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: {
          ...message,
          references: [],
          normalizedMarkdown: "spawn codex ENOENT",
          richContent: {
            schemaVersion: 1,
            value: {
              type: "agent_update",
              updateKind: "failure",
              assignmentId: "assignment:launch",
              agentRunId: null,
              payload: { launchFailure: true },
            },
          },
        },
      },
    });
    await tick();

    const failure = target.querySelector("[data-chat-failure]");
    expect(failure?.querySelector(".notice-message")?.textContent)
      .toBe("You could not start: Chat could not finish that action, so try again.");
    expect(target.textContent).not.toContain("spawn codex ENOENT");
    expect(target.querySelector(".message-copy")).toBeNull();
    expect(failure?.querySelector("[data-notice-retry]")).toBeNull();
    expect(failure?.querySelector("[data-notice-copy]")).not.toBeNull();
  });

  it("says in the person's language that only the owner can prompt the agent", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: {
        message: {
          ...message,
          references: [],
          normalizedMarkdown: "Stored diagnostic text",
          richContent: { schemaVersion: 1, value: { type: "agent_update", updateKind: "owner_only", payload: {} } },
        },
      },
    });
    await tick();

    expect(target.querySelector(".message-copy")?.textContent).toBe("Only its owner can prompt this agent.");
    expect(target.textContent).not.toContain("Stored diagnostic text");
    expect(target.querySelector("[data-chat-failure]")).toBeNull();
  });

  it("offers Edit and Delete only on a live message the local person wrote, and deletes after confirming", async () => {
    target = document.createElement("div");
    document.body.append(target);
    const onEdit = vi.fn();
    const onDelete = vi.fn(() => Promise.resolve());
    component = mount(ChatOrganizationalMessage, { target, props: { message, onEdit, onDelete } });
    await tick();

    target.querySelector<HTMLButtonElement>("[data-message-action=\"more\"]")?.click();
    await tick();
    const menu = document.body.querySelector("[data-chat-message-menu]");
    expect([...(menu?.querySelectorAll("[data-message-menu-action]") ?? [])].map((item) => item.getAttribute("data-message-menu-action")))
      .toEqual(["edit", "delete", "sent-from"]);
    menu?.querySelector<HTMLButtonElement>("[data-message-menu-action=\"delete\"]")?.click();
    await tick();
    expect(onDelete).not.toHaveBeenCalled();
    [...document.body.querySelectorAll<HTMLButtonElement>(".confirm-dialog button")].at(-1)?.click();
    await tick();
    expect(onDelete).toHaveBeenCalledWith(message);
    expect(document.body.querySelector("[data-chat-message-menu]")).toBeNull();

    await unmount(component);
    const agent: ChatParticipantRead = { ...localParticipant, id: "participant:atlas", kind: "ai_agent", displayName: "Atlas" };
    component = mount(ChatOrganizationalMessage, { target, props: { message: { ...message, author: agent }, onEdit, onDelete } });
    await tick();
    target.querySelector<HTMLButtonElement>("[data-message-action=\"more\"]")?.click();
    await tick();
    expect(document.body.querySelector("[data-chat-message-menu]")).toBeNull();
  });

  it("shows a deleted message as a placeholder without its text or actions, and marks an edited one", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: { message: { ...message, normalizedMarkdown: "", references: [], deletedAt: "2026-08-12T21:00:00.000Z" }, onEdit: vi.fn(), onDelete: vi.fn() },
    });
    await tick();
    expect(target.querySelector("[data-message-deleted]")?.textContent).toBe("Message deleted");
    expect(target.querySelector(".message-copy")).toBeNull();
    expect(target.querySelector("[data-message-action-kind]")).toBeNull();

    await unmount(component);
    component = mount(ChatOrganizationalMessage, { target, props: { message: { ...message, editedAt: "2026-08-12T20:30:00.000Z" } } });
    await tick();
    expect(target.querySelector("[data-message-edited]")?.textContent).toBe("(edited)");
  });

  it("counts saved reactions, names who left them, and toggles through the given handler", async () => {
    const onToggleReaction = vi.fn().mockResolvedValue(undefined);
    const reactions: ChatMessageRead["reactions"] = [{
      value: "emoji:👍",
      people: [
        { participantId: "person:Ana", displayName: "Ana", isSelf: false },
        { participantId: localParticipant.id, displayName: null, isSelf: true },
      ],
    }];
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatOrganizationalMessage, { target, props: { message: { ...message, reactions }, onToggleReaction } });
    await tick();

    const chip = target.querySelector<HTMLButtonElement>(".message-reaction-chip");
    expect(chip?.querySelector("span:last-child")?.textContent).toBe("2");
    expect(chip?.getAttribute("aria-pressed")).toBe("true");
    expect(chip?.dataset.appTooltip).toContain("Ana");
    chip?.click();
    expect(onToggleReaction).toHaveBeenCalledWith(expect.objectContaining({ itemId: message.itemId }), "emoji:👍");

    await unmount(component);
    component = mount(ChatOrganizationalMessage, {
      target,
      props: { message: { ...message, reactions, normalizedMarkdown: "", references: [], deletedAt: "2026-08-12T21:00:00.000Z" }, onToggleReaction },
    });
    await tick();
    expect(target.querySelector(".message-reaction-chip")).toBeNull();
  });
});
