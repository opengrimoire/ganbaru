import { describe, expect, it } from "vitest";
import type { SearchResult } from "$lib/api/navigation-search";
import {
  answerDraftSearch,
  completeDraftQuery,
  draftCompletion,
  draftFoundNothing,
  failDraftSearch,
  highlightSegments,
  moveDraftHighlight,
  openSearchDraft,
  pickDraftRow,
  placeRow,
  refreshDraftSearch,
  setDraftQuery,
  tabRows,
  type SearchDraftState,
  type SearchDraftStep,
  type SearchTabRow,
} from "./draft";

function result(kind: SearchResult["kind"], id: string, title = id): SearchResult {
  return { key: `${kind}:${id}`, kind, id, title, route: [], projectId: null, highlights: [], dimmed: false };
}

function answeredRows(rows: SearchTabRow[]): SearchDraftState {
  const opened = openSearchDraft();
  return answerDraftSearch(opened.state, opened.request?.token ?? 0, rows).state;
}

function answered(results: SearchResult[]): SearchDraftState {
  return answeredRows(results.map(placeRow));
}

/** Answer the step's search with `results`. */
function answer(step: SearchDraftStep, results: SearchResult[]): SearchDraftState {
  return answerDraftSearch(step.state, step.request?.token ?? 0, results.map(placeRow)).state;
}

describe("search draft", () => {
  it("opens by searching for what shows before anything is typed", () => {
    const { state, request } = openSearchDraft();
    expect(request).toEqual({ token: 1, query: "" });
    expect(state.pending).toEqual(request);
    expect(state.answeredQuery).toBeNull();
  });

  it("keeps the previous rows while a newer search is pending, and ignores older answers", () => {
    const shown = answered([result("view", "old")]);
    const first = setDraftQuery(shown, "a");
    const second = setDraftQuery(first.state, "ab");
    expect(second.state.rows.map((row) => row.key)).toEqual(["view:old"]);
    const stale = answerDraftSearch(second.state, first.request?.token ?? 0, [placeRow(result("page", "a"))]);
    expect(stale.state).toBe(second.state);
    const fresh = answerDraftSearch(second.state, second.request?.token ?? 0, [placeRow(result("page", "ab"))]);
    expect(fresh.state.rows.map((row) => row.key)).toEqual(["page:ab"]);
    expect(fresh.state.pending).toBeNull();
    expect(fresh.state.highlight).toBe(0);
  });

  it("keeps saying nothing was found while the next search is pending, until it answers", () => {
    const opened = answered([]);
    expect(draftFoundNothing(opened)).toBe(false);
    const typing = setDraftQuery(opened, "x");
    expect(draftFoundNothing(typing.state)).toBe(false);
    const none = answer(typing, []);
    expect(draftFoundNothing(none)).toBe(true);
    const more = setDraftQuery(none, "xq");
    expect(draftFoundNothing(more.state)).toBe(true);
    expect(draftFoundNothing(answer(more, [result("page", "xq")]))).toBe(false);
    const cleared = setDraftQuery(none, "");
    expect(draftFoundNothing(cleared.state)).toBe(true);
    expect(draftFoundNothing(answer(cleared, []))).toBe(false);
  });

  it("does not search again for the same text", () => {
    expect(setDraftQuery(answered([]), "").request).toBeUndefined();
  });

  it("holds a pick made while a search is pending until its rows arrive", () => {
    const typing = setDraftQuery(answered([result("view", "old")]), "new");
    const held = pickDraftRow(typing.state, null);
    expect(held.pick).toBeUndefined();
    const arrived = answerDraftSearch(
      held.state,
      typing.request?.token ?? 0,
      [placeRow(result("page", "first")), placeRow(result("page", "second"))],
    );
    expect(arrived.pick).toBe(0);
    expect(arrived.state.queuedPick).toBeNull();
  });

  it("keeps a held pick when the places change and the same text searches again", () => {
    const typing = setDraftQuery(answered([]), "road");
    const held = pickDraftRow(typing.state, null);
    const refreshed = refreshDraftSearch(held.state);
    expect(refreshed.request).toMatchObject({ query: "road", token: (typing.request?.token ?? 0) + 1 });
    const arrived = answerDraftSearch(refreshed.state, refreshed.request?.token ?? 0, [placeRow(result("page", "roadmap"))]);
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

  it("picks a clicked row only when it exists, and nothing when there are no rows", () => {
    const state = answered([result("page", "a"), result("page", "b")]);
    expect(pickDraftRow(state, 1).pick).toBe(1);
    expect(pickDraftRow(state, 4).pick).toBeUndefined();
    expect(pickDraftRow(answered([]), null).pick).toBeUndefined();
  });

  it("wraps the highlight around the rows", () => {
    const typed = setDraftQuery(answered([]), "p");
    const state = answer(typed, [result("page", "a"), result("page", "b")]);
    expect(moveDraftHighlight(state, -1).state.highlight).toBe(1);
    expect(moveDraftHighlight(moveDraftHighlight(state, 1).state, 1).state.highlight).toBe(0);
    expect(moveDraftHighlight(answer(typed, []), 1).state.highlight).toBe(0);
  });

  it("highlights nothing before anything is typed, and starts from either end", () => {
    const state = answered([result("page", "a"), result("page", "b")]);
    expect(state.highlight).toBe(-1);
    expect(pickDraftRow(state, null).pick).toBeUndefined();
    expect(moveDraftHighlight(state, 1).state.highlight).toBe(0);
    expect(moveDraftHighlight(state, -1).state.highlight).toBe(1);
  });
});

describe("inline completion", () => {
  it("completes typed text with the rest of the top pick's title, ignoring case and accents", () => {
    const typed = setDraftQuery(answered([]), "cafe n");
    const state = answer(typed, [result("page", "n1", "Café notes"), result("page", "n2", "Cafe nights")]);
    expect(draftCompletion(state)).toBe("otes");
    const completed = completeDraftQuery(state);
    expect(completed.request).toMatchObject({ query: "cafe notes" });
    expect(completed.state.query).toBe("cafe notes");
    expect(draftCompletion(answer(completed, [result("page", "n1", "Café notes")]))).toBe("");
  });

  it("offers no completion when the top pick matched elsewhere than the start of its title", () => {
    const state = answer(setDraftQuery(answered([]), "notes"), [result("page", "n1", "Café notes")]);
    expect(draftCompletion(state)).toBe("");
    expect(completeDraftQuery(state).request).toBeUndefined();
  });

  it("completes a channel name typed with or without its mark", () => {
    const channel = result("channel", "c1", "#planning");
    expect(draftCompletion(answer(setDraftQuery(answered([]), "pl"), [channel]))).toBe("anning");
    expect(draftCompletion(answer(setDraftQuery(answered([]), "#pl"), [channel]))).toBe("anning");
    expect(draftCompletion(answer(setDraftQuery(answered([]), "#"), [channel]))).toBe("planning");
  });

  it("keeps completing from the top pick shown while the next search is pending, as long as it still fits", () => {
    const shown = answer(setDraftQuery(answered([]), "pl"), [result("page", "n1", "Planning")]);
    expect(draftCompletion(setDraftQuery(shown, "pla").state)).toBe("nning");
    expect(draftCompletion(setDraftQuery(shown, "plu").state)).toBe("");
  });

  it("offers no completion before a search answers, after a deletion, or off the top pick", () => {
    const rows = [result("page", "n1", "Planning"), result("page", "n2", "Plant care")];
    const typed = setDraftQuery(answered([]), "plan");
    expect(draftCompletion(typed.state)).toBe("");
    const shown = answer(typed, rows);
    expect(draftCompletion(shown)).toBe("ning");
    expect(draftCompletion(moveDraftHighlight(shown, 1).state)).toBe("");
    const deleted = answer(setDraftQuery(shown, "pla"), rows);
    expect(draftCompletion(deleted)).toBe("");
    expect(draftCompletion(answer(setDraftQuery(deleted, "plan"), rows))).toBe("ning");
  });

  it("never completes blank text or an open tab row", () => {
    expect(draftCompletion(answer(setDraftQuery(answered([]), "  "), [result("page", "n1", "  Notes")]))).toBe("");
    const typed = setDraftQuery(answered([]), "t");
    const tabs = answerDraftSearch(typed.state, typed.request?.token ?? 0, [{ type: "tab", key: "tab:t", tabId: "t" }]);
    expect(draftCompletion(tabs.state)).toBe("");
  });
});

describe("search draft rows before typing", () => {
  it("lists the open tabs it is given, in order", () => {
    expect(tabRows(["t1", "t2"]).map((row) => row.key)).toEqual(["tab:t1", "tab:t2"]);
  });

  it("lists nothing when no tabs are given", () => {
    expect(tabRows([])).toEqual([]);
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
