export interface MusicReviewTreeViewState {
  search: string;
  /** The only open group of the tree, null when the user closed it, or undefined until one is opened. */
  openGroupId: string | null | undefined;
  collapsedFolderIds: string[];
  selectedItemIds: string[];
  selectedFolderIds: string[];
  scrollTop: number;
  /** The active track that was last brought into view, so coming back keeps the group the user left open. */
  revealedItemId: string | null;
  /** The folder where the user opened a track, which review follows when several playlists hold the track. */
  openedFolderId: string | null;
}

export interface MusicReviewWorkspaceViewState {
  inlineCreateOpen: boolean;
  newPlaylistName: string;
  newPlaylistIcon: string;
  managingPlaylists: boolean;
  membershipBaselines: Record<string, string>;
  sessionSkippedIds: string[];
}

export interface MusicBuilderContextViewState {
  selectedSourceId: string | null;
  reviewPanel: "folders" | "issues";
  reviewIssueGroup: import("$lib/music/library/issue-presentation").MusicIssueGroup | null;
}

export function createMusicReviewTreeViewState(): MusicReviewTreeViewState {
  return { search: "", openGroupId: undefined, collapsedFolderIds: [], selectedItemIds: [], selectedFolderIds: [], scrollTop: 0, revealedItemId: null, openedFolderId: null };
}

export function createMusicReviewWorkspaceViewState(): MusicReviewWorkspaceViewState {
  return {
    inlineCreateOpen: false,
    newPlaylistName: "",
    newPlaylistIcon: "lucide:list-music",
    managingPlaylists: false,
    membershipBaselines: {},
    sessionSkippedIds: [],
  };
}

export function createMusicBuilderContextViewState(): MusicBuilderContextViewState {
  return {
    selectedSourceId: null,
    reviewPanel: "folders",
    reviewIssueGroup: null,
  };
}
