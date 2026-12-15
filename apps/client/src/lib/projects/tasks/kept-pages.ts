import type { ProjectTaskViewPage, ProjectTaskViewRequest } from "$lib/projects/types";

interface KeptTaskPage {
  /** The query the rows answer, without page cursors. */
  readonly query: string;
  /** The loaded page, with every page appended to it. */
  readonly page: ProjectTaskViewPage;
}

function queryOf(request: ProjectTaskViewRequest): string {
  return JSON.stringify({ ...request, cursor: undefined, columnCursors: {} });
}

/**
 * The task page last read for each project whose rows stay in memory, so returning to that project shows it without
 * a read. A change to a project forgets its page, and a read that started before the change is not kept.
 */
export class KeptTaskPages {
  readonly #pages = new Map<string, KeptTaskPage>();
  #revision = 0;

  /** Token to take before a read and to pass to {@link keep} with its result. */
  get revision(): number {
    return this.#revision;
  }

  /** The kept page that answers a request exactly, with the pages appended to it. */
  find(request: ProjectTaskViewRequest): ProjectTaskViewPage | null {
    const kept = this.#pages.get(request.projectId);
    return kept && kept.query === queryOf(request) ? kept.page : null;
  }

  /**
   * Keep the page a read produced, replacing the project's earlier one.
   *
   * @param request - The request the read answered.
   * @param page - The page now shown, including earlier pages when the read appended one.
   * @param append - Whether the read appended to the page already kept, which then has to be there.
   * @param revision - The {@link revision} from before the read.
   */
  keep(request: ProjectTaskViewRequest, page: ProjectTaskViewPage, append: boolean, revision: number): void {
    const query = queryOf(request);
    const continues = !append || this.#pages.get(request.projectId)?.query === query;
    if (revision !== this.#revision || !continues) this.#pages.delete(request.projectId);
    else this.#pages.set(request.projectId, { query, page });
  }

  /** Forget changed projects' pages, or every page when no projects are named. */
  invalidate(projectIds?: Iterable<string>): void {
    this.#revision += 1;
    if (!projectIds) this.#pages.clear();
    else for (const projectId of projectIds) this.#pages.delete(projectId);
  }

  /** Forget the pages of projects whose rows left memory. */
  retain(projectIds: ReadonlySet<string>): void {
    for (const projectId of this.#pages.keys()) {
      if (!projectIds.has(projectId)) this.#pages.delete(projectId);
    }
  }
}
