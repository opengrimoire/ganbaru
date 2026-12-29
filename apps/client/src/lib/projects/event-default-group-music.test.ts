import { afterEach, describe, expect, it } from "vitest";
import { setConfigKey } from "$lib/vault/config";
import {
  followsGroupMusic,
  GROUP_MUSIC_BY_PROJECT_CONFIG_KEY,
  groupMusicChoice,
  newEventMusicOwner,
  parseGroupMusicChoice,
  saveGroupMusicChoice,
} from "./event-default-group-music";

afterEach(() => {
  setConfigKey(GROUP_MUSIC_BY_PROJECT_CONFIG_KEY, undefined);
});

describe("followsGroupMusic", () => {
  it("never follows a group the project is not in, whatever was chosen", () => {
    expect(followsGroupMusic({ groupId: null, choice: undefined, hasOwnMusic: false })).toBe(false);
    expect(followsGroupMusic({ groupId: null, choice: true, hasOwnMusic: false })).toBe(false);
  });

  it("follows the group without a choice only while the project has no music of its own", () => {
    expect(followsGroupMusic({ groupId: "group-1", choice: undefined, hasOwnMusic: false })).toBe(true);
    expect(followsGroupMusic({ groupId: "group-1", choice: undefined, hasOwnMusic: true })).toBe(false);
  });

  it("lets the choice win over the music the project has", () => {
    expect(followsGroupMusic({ groupId: "group-1", choice: true, hasOwnMusic: true })).toBe(true);
    expect(followsGroupMusic({ groupId: "group-1", choice: false, hasOwnMusic: false })).toBe(false);
  });
});

describe("newEventMusicOwner", () => {
  it("gives a project that follows its group the music of the group", () => {
    expect(newEventMusicOwner(
      { kind: "project", id: "project-1" },
      { groupId: "group-1", choice: undefined, hasOwnMusic: false },
    )).toEqual({ kind: "event-default", id: "group-1" });
  });

  it("keeps the music of a project that has its own or sits outside a group", () => {
    const own = { kind: "project-default", id: "project-1" };
    expect(newEventMusicOwner(
      { kind: "project", id: "project-1" },
      { groupId: "group-1", choice: undefined, hasOwnMusic: true },
    )).toEqual(own);
    expect(newEventMusicOwner(
      { kind: "project", id: "project-1" },
      { groupId: null, choice: true, hasOwnMusic: false },
    )).toEqual(own);
  });

  it("leaves groups and events without a project with their own music", () => {
    const input = { groupId: "group-1", choice: true, hasOwnMusic: false };
    expect(newEventMusicOwner({ kind: "group", id: "group-2" }, input)).toEqual({ kind: "event-default", id: "group-2" });
    expect(newEventMusicOwner({ kind: "none" }, input)).toEqual({ kind: "event-default", id: "no-project" });
  });
});

describe("the stored choice", () => {
  it("is undefined until the person chooses, and keeps a refusal apart from no choice", () => {
    expect(groupMusicChoice("project-1")).toBeUndefined();
    saveGroupMusicChoice("project-1", false);
    expect(groupMusicChoice("project-1")).toBe(false);
    expect(groupMusicChoice("project-2")).toBeUndefined();
    saveGroupMusicChoice("project-1", true);
    expect(groupMusicChoice("project-1")).toBe(true);
  });

  it("reads a stored value that is not a boolean as no choice", () => {
    expect(parseGroupMusicChoice("true")).toBeUndefined();
    expect(parseGroupMusicChoice(1)).toBeUndefined();
    expect(parseGroupMusicChoice(null)).toBeUndefined();
  });
});
