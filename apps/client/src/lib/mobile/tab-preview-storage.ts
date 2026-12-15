import { VIEW_SNAPSHOT_TYPE } from "$lib/api/view-snapshot";
import { parseWorkspaceTabLocation, type WorkspaceTabLocation } from "$lib/workspace-tabs/model";

/** The image of a tab's page, with the place and theme it shows and when it was copied. */
export interface MobileTabPreview {
  tabId: string;
  location: WorkspaceTabLocation;
  themeId: string;
  image: Blob;
  capturedAtMs: number;
}

/** Where tab previews outlive the app process. */
export interface MobileTabPreviewStorage {
  /** The stored previews of `tabIds`, without those that have none. */
  read(tabIds: readonly string[]): Promise<MobileTabPreview[]>;
  /** Stores a preview over the tab's earlier one. */
  write(preview: MobileTabPreview): Promise<void>;
  remove(tabIds: readonly string[]): Promise<void>;
  /** Deletes every preview copied before `capturedAtMs`, whichever tab it belongs to. */
  removeOlderThan(capturedAtMs: number): Promise<void>;
}

const DATABASE_NAME = "ganbaru.tab-previews";
/** Raise it when the shape of a stored preview changes; opening the database then starts an empty store. */
const DATABASE_VERSION = 2;
const PREVIEWS = "previews";
const CAPTURED_AT = "capturedAtMs";

/** Reads a stored preview, or null when it does not have the current shape. */
export function parseMobileTabPreview(value: unknown): MobileTabPreview | null {
  if (typeof value !== "object" || value === null) return null;
  const { tabId, location: storedLocation, themeId, image, capturedAtMs } = value as Readonly<Record<string, unknown>>;
  const location = parseWorkspaceTabLocation(storedLocation);
  if (typeof tabId !== "string" || typeof themeId !== "string" || !location) return null;
  if (!(image instanceof Blob) || image.type !== VIEW_SNAPSHOT_TYPE) return null;
  if (typeof capturedAtMs !== "number" || !Number.isFinite(capturedAtMs)) return null;
  return { tabId, location, themeId, image, capturedAtMs };
}

function requested<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("The tab preview request failed"));
  });
}

function completed(transaction: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    transaction.onabort = () => reject(transaction.error ?? new Error("The tab preview change was cancelled"));
  });
}

/** Creates the store of this version, over the previews an earlier version stored in another shape. */
export function upgradePreviewDatabase(
  database: Pick<IDBDatabase, "objectStoreNames" | "deleteObjectStore" | "createObjectStore">,
): void {
  if (database.objectStoreNames.contains(PREVIEWS)) database.deleteObjectStore(PREVIEWS);
  database.createObjectStore(PREVIEWS, { keyPath: "tabId" }).createIndex(CAPTURED_AT, CAPTURED_AT);
}

function openDatabase(): Promise<IDBDatabase> {
  const request = indexedDB.open(DATABASE_NAME, DATABASE_VERSION);
  request.onupgradeneeded = () => {
    upgradePreviewDatabase(request.result);
  };
  return requested(request);
}

/**
 * Stores previews in the webview's own database, which lives in the app's private storage next to the saved tabs and
 * is left out of Android backups. It holds images, which would crowd the saved tabs out of `localStorage`.
 */
export function createMobileTabPreviewDatabase(): MobileTabPreviewStorage {
  let opened: Promise<IDBDatabase> | null = null;

  /** The open database; a failed opening is retried by the next caller. */
  function database(): Promise<IDBDatabase> {
    opened ??= openDatabase().catch((error: unknown) => {
      opened = null;
      throw error;
    });
    return opened;
  }

  async function change(apply: (previews: IDBObjectStore) => void): Promise<void> {
    const transaction = (await database()).transaction(PREVIEWS, "readwrite");
    const done = completed(transaction);
    apply(transaction.objectStore(PREVIEWS));
    await done;
  }

  return {
    async read(tabIds) {
      const previews = (await database()).transaction(PREVIEWS, "readonly").objectStore(PREVIEWS);
      const values = await Promise.all(tabIds.map((id) => requested<unknown>(previews.get(id))));
      return values.map(parseMobileTabPreview).filter((preview) => preview !== null);
    },
    write: (preview) => change((previews) => { previews.put(preview); }),
    remove: (tabIds) => change((previews) => { for (const id of tabIds) previews.delete(id); }),
    removeOlderThan: (capturedAtMs) => change((previews) => {
      const cursor = previews.index(CAPTURED_AT).openCursor(IDBKeyRange.upperBound(capturedAtMs, true));
      cursor.onsuccess = () => {
        cursor.result?.delete();
        cursor.result?.continue();
      };
    }),
  };
}
