import { describe, expect, it } from "vitest";
import type { SearchResult } from "$lib/api/navigation-search";
import {
  answerDraftSearch,
  browseRows,
  createRows,
  failDraftSearch,
  highlightSegments,
  moveDraftHighlight,
  openSearchDraft,
  pickDraftRow,
  placeRow,
  refreshDraftSearch,
  scopeDraftIn,
  scopeDraftOut,
  scopeDraftTo,
  setDraftQuery,
  SEARCH_DRAFT_RECENT_LIMIT,
  type SearchDraftState,
  type SearchTabRow,
} from "./draft";

function result(kind: SearchResult["kind"], id: string, hasChildren = false): SearchResult {
  return { key: `${kind}:${id}`, kind, id, title: id, path: [], projectId: null, highlights: [], dimmed: false, hasChildren };
}

function answeredRows(rows: SearchTabRow[]): SearchDraftState {
  const opened = openSearchDraft();
  return answerDraftSearch(opened.state, opened.request?.token ?? 0, rows, false).state;
}

function answered(results: SearchResult[]): SearchDraftState {
  return answeredRows(results.map(placeRow));
}

describe("search draft", () => {
  it("opens by searching for what shows before anything is typed", () => {
    const { state, request } = openSearchDraft();
    expect(request).toEqual({ token: 1, query: "", scope: null });
    expect(state.pending).toEqual(request);
    expect(state.answered).toBe(false);
  });

  it("keeps the previous rows while a newer search is pending, and ignores older answers", () => {
    const shown = answered([result("project", "old")]);
    const first = setDraftQuery(shown, "a");
    const second = setDraftQuery(first.state, "ab");
    expect(second.state.rows.map((row) => row.key)).toEqual(["project:old"]);
    const stale = answerDraftSearch(second.state, first.request?.token ?? 0, [placeRow(result("page", "a"))], false);
    expect(stale.state).toBe(second.state);
    const fresh = answerDraftSearch(second.state, second.request?.token ?? 0, [placeRow(result("page", "ab"))], false);
    expect(fresh.state.rows.map((row) => row.key)).toEqual(["page:ab"]);
    expect(fresh.state.pending).toBeNull();
  });

  it("does not search again for the same text", () => {
    const state = answered([]);
    expect(setDraftQuery(state, "").request).toBeUndefined();
  });

  it("holds a pick made while a search is pending until its rows arrive", () => {
    const typing = setDraftQuery(answered([result("project", "old")]), "new");
    const held = pickDraftRow(typing.state, null);
    expect(held.pick).toBeUndefined();
    const arrived = answerDraftSearch(
      held.state,
      typing.request?.token ?? 0,
      [placeRow(result("page", "first")), placeRow(result("page", "second"))],
      false,
    );
    expect(arrived.pick).toBe(0);
    expect(arrived.state.queuedPick).toBeNull();
  });

  it("keeps a held pick when the places change and the same text searches again", () => {
    const typing = setDraftQuery(answered([]), "road");
    const held = pickDraftRow(typing.state, null);
    const refreshed = refreshDraftSearch(held.state);
    expect(refreshed.request).toMatchObject({ query: "road", token: (typing.request?.token ?? 0) + 1 });
    const arrived = answerDraftSearch(refreshed.state, refreshed.request?.token ?? 0, [placeRow(result("page", "roadmap"))], false);
    expect(arrived.pick).toBe(0);
  });

  it("drops a held pick when the text changes again or the search fails", () => {
    const typing = setDraftQuery(answered([]), "a");
    const held = pickDraftRow(typing.state, 1);
    const retyped = setDraftQuery(held.state, "ab");
    expect(retyped.state.queuedPick).toBeNull();
    const failed = failDraftSearch(retyped.state, retyped.request?.token ?? 0, new Error("disk"));
    expect(failed.state.failure?.error).toEqual(new Error("disk"));
    expect(failed.state.pending).toBeNull();
    expect(failDraftSearch(failed.state, 1, new Error("late")).state).toBe(failed.state);
  });

  it("picks a numbered row only when it exists", () => {
    const state = answered([result("page", "a"), result("page", "b")]);
    expect(pickDraftRow(state, 1).pick).toBe(1);
    expect(pickDraftRow(state, 4).pick).toBeUndefined();
  });

  it("wraps the highlight around the rows", () => {
    const state = answered([result("page", "a"), result("page", "b")]);
    expect(moveDraftHighlight(state, -1).state.highlight).toBe(1);
    expect(moveDraftHighlight(moveDraftHighlight(state, 1).state, 1).state.highlight).toBe(0);
    expect(moveDraftHighlight(answered([]), 1).state.highlight).toBe(0);
  });

  it("searches inside a place that holds others and back out, keeping the text on the way out", () => {
    const state = answered([result("group", "work", true), result("page", "leaf")]);
    expect(scopeDraftIn(state, 1).request).toBeUndefined();
    const inside = scopeDraftIn(setDraftQuery(state, "wo").state);
    expect(inside.request).toBeUndefined();
    const ready = scopeDraftIn(state);
    expect(ready.request).toMatchObject({ query: "", scope: "group:work" });
    expect(ready.state.scopes).toEqual([{ key: "group:work", title: "work" }]);
    const typed = setDraftQuery(ready.state, "plan");
    const out = scopeDraftOut(typed.state);
    expect(out.request).toMatchObject({ query: "plan", scope: null });
    expect(scopeDraftOut(out.state).request).toBeUndefined();
  });

  it("goes back to a breadcrumb's scope", () => {
    const outer = scopeDraftIn(answered([result("group", "work", true)]));
    const inner = answerDraftSearch(outer.state, outer.request?.token ?? 0, [placeRow(result("project", "p", true))], false);
    const deeper = scopeDraftIn(inner.state);
    expect(deeper.state.scopes).toHaveLength(2);
    expect(scopeDraftTo(deeper.state, 1).request).toMatchObject({ scope: "group:work" });
    expect(scopeDraftTo(deeper.state, 0).request).toMatchObject({ scope: null });
    expect(scopeDraftTo(deeper.state, 2).request).toBeUndefined();
  });

  it("leaves a scope that no longer exists and searches again outside it", () => {
    const inside = scopeDraftIn(answered([result("folder", "gone", true)]));
    const missing = answerDraftSearch(inside.state, inside.request?.token ?? 0, [], true);
    expect(missing.state.scopes).toEqual([]);
    expect(missing.request).toMatchObject({ scope: null });
  });
});

describe("search draft rows before typing", () => {
  it("lists recent places first, then the kinds not already among them", () => {
    const recent = [result("page", "n1"), result("kind", "calendar")];
    const kinds = [result("kind", "calendar"), result("kind", "notes")];
    expect(browseRows(recent, kinds).map((row) => row.key)).toEqual(["page:n1", "kind:calendar", "kind:notes"]);
  });

  it("lists open tabs after the places", () => {
    const rows = browseRows([result("page", "n1")], [], ["t1"]);
    expect(rows).toEqual([placeRow(result("page", "n1")), { type: "tab", key: "tab:t1", tabId: "t1" }]);
    expect(scopeDraftIn(answeredRows(rows), 1).request).toBeUndefined();
  });

  it("caps the recent places so the kinds stay within reach", () => {
    const recent = Array.from({ length: SEARCH_DRAFT_RECENT_LIMIT + 3 }, (_, index) => result("page", `n${index}`));
    const rows = browseRows(recent, [result("kind", "calendar")]);
    expect(rows).toHaveLength(SEARCH_DRAFT_RECENT_LIMIT + 1);
    expect(rows.at(-1)?.key).toBe("kind:calendar");
  });
});

describe("highlight segments", () => {
  it("cuts a title at the matched ranges", () => {
    expect(highlightSegments("Road map", [[0, 2], [5, 8]])).toEqual([
      { text: "Ro", match: true },
      { text: "ad ", match: false },
      { text: "map", match: true },
    ]);
  });

  it("counts UTF-16 units, so accents and emoji keep their place", () => {
    expect(highlightSegments("🚀 Café", [[3, 7]])).toEqual([
      { text: "🚀 ", match: false },
      { text: "Café", match: true },
    ]);
  });

  it("clamps ranges that overlap or run past the title", () => {
    expect(highlightSegments("abc", [[0, 2], [1, 9]])).toEqual([
      { text: "ab", match: true },
      { text: "c", match: true },
    ]);
    expect(highlightSegments("abc", [[5, 9]])).toEqual([{ text: "abc", match: false }]);
  });
});

describe("create rows", () => {
  it("creates a project at the top or in a group, and a note inside a project, folder, or note", () => {
    expect(createRows("  Plan  ", null)).toEqual([
      { type: "create", key: "create:project:Plan", create: { type: "project", name: "Plan", groupId: null } },
    ]);
    expect(createRows("Plan", "group:g1")).toMatchObject([{ create: { type: "project", groupId: "g1" } }]);
    for (const kind of ["project", "folder", "page"] as const) {
      expect(createRows("Plan", `${kind}:x:1`)).toMatchObject([
        { key: "create:page:Plan", create: { type: "page", title: "Plan", parent: { kind, id: "x:1" } } },
      ]);
    }
  });

  it("offers nothing to create for blank text or a place that holds nothing created here", () => {
    expect(createRows("   ", null)).toEqual([]);
    expect(createRows("Plan", "channel:c1")).toEqual([]);
    expect(createRows("Plan", "kind:calendar")).toEqual([]);
    expect(createRows("Plan", "unknown:1")).toEqual([]);
    expect(createRows("Plan", "page:")).toEqual([]);
  });

  it("highlights nothing when only something to create is listed, so Enter after a typo creates nothing", () => {
    const typed = setDraftQuery(answered([]), "Pln");
    const create = createRows("Pln", null);
    const step = answerDraftSearch(typed.state, typed.request?.token ?? 0, create, false);
    expect(step.state.highlight).toBe(-1);
    expect(pickDraftRow(step.state, null).pick).toBeUndefined();
    expect(pickDraftRow(step.state, 0).pick).toBe(0);
    expect(moveDraftHighlight(step.state, 1).state.highlight).toBe(0);
    expect(moveDraftHighlight(step.state, -1).state.highlight).toBe(0);
    const queued = pickDraftRow(typed.state, null);
    expect(answerDraftSearch(queued.state, typed.request?.token ?? 0, create, false).pick).toBeUndefined();
    const matched = answerDraftSearch(typed.state, typed.request?.token ?? 0, [placeRow(result("page", "Plan")), ...create], false);
    expect(matched.state.highlight).toBe(0);
  });
});
