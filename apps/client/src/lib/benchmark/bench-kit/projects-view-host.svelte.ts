/**
 * Hosts the real Projects task query controller the way `ProjectsView.svelte` drives it, without mounting the view.
 *
 * The effects below are the view's own wiring for task pages: load the open view's optional data, apply its saved
 * query, and reload the current task page whenever the query or the store's task mutation revision changes. Needs
 * jsdom, since Svelte effects do not run in the node environment.
 */
import { flushSync } from "svelte";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { ProjectsStore } from "$lib/stores/projects.svelte";
import { ProjectTaskQueryController } from "$lib/components/projects/task-query-controller.svelte";
import { settle } from "./ipc";

type ControllerInput = ConstructorParameters<typeof ProjectTaskQueryController>[0];

/** A hosted controller over one Projects store. */
export interface ProjectsViewHost {
  readonly taskQuery: ProjectTaskQueryController;
  /** Task ids the hosted view keeps selected; selected tasks stay loaded when the first page reloads. */
  selectedTaskIds: string[];
  /** Run effects and let IPC answers land, repeatedly, until chained loads settle. */
  drain(rounds?: number): Promise<void>;
  /** Stop the effects and flush any pending query save. */
  dispose(): void;
}

/** Translator that returns the key; the counted paths render no text. */
const translateKey = ((key: string) => key) as Translate;

/**
 * Host the controller over a Projects store.
 *
 * @param projects The real Projects store of one pane.
 * @returns The host; call `dispose()` when the bench ends.
 */
export function hostProjectsView(projects: ProjectsStore): ProjectsViewHost {
  const taskQuery = new ProjectTaskQueryController({
    projects,
    calendar: { sourceEvents: [] } as unknown as ControllerInput["calendar"],
    translate: translateKey,
  });
  const host = $state({ selectedTaskIds: [] as string[] });
  const stop = $effect.root(() => {
    $effect(() => {
      const view = projects.activeTaskView;
      const project = projects.selectedProject;
      if (!project || !view) return;
      void projects.ensureProjectViewData(project.id, view).catch((error: unknown) => {
        console.error("bench Projects view data failed", error);
      });
    });
    $effect(() => {
      taskQuery.syncViewQuery();
    });
    $effect(() => {
      void projects.activeTaskView;
      void taskQuery.queryReady;
      void taskQuery.filterState;
      void taskQuery.sections;
      void taskQuery.allEvents;
      taskQuery.loadCurrent(host.selectedTaskIds, null);
    });
  });
  return {
    taskQuery,
    get selectedTaskIds() {
      return host.selectedTaskIds;
    },
    set selectedTaskIds(taskIds: string[]) {
      host.selectedTaskIds = taskIds;
    },
    async drain(rounds = 6) {
      for (let round = 0; round < rounds; round += 1) {
        flushSync();
        await settle();
      }
      flushSync();
    },
    dispose() {
      stop();
      taskQuery.dispose();
    },
  };
}
