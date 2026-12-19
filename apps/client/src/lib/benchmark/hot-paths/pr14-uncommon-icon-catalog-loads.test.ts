// @vitest-environment jsdom

/**
 * PR14 (`interaction.md`): an uncommon icon loads the whole Lucide catalog.
 *
 * Mounts the real `ProjectIcon` and the real `NotesPageIcon` for 50 Lucide icons outside the set `ProjectIcon`
 * bundles, the way a sidebar of projects or pages renders them. The catalog module is replaced by a passthrough
 * mock that counts its evaluations, which stand for the 684 KB catalog chunk the app downloads and parses. Both
 * components render in one window, as the sidebar and Notes do, so they share one module registry; each mount waits
 * until no icon shows its bundled fallback, so every catalog lookup has landed.
 *
 * Counted unit: `catalogLoads`, evaluations of `lucide-catalog.generated`. At the pin `CATALOG_LOADS_TODAY` (1): the
 * `ProjectIcon` batch triggers it, through the dynamic import each instance's effect starts for a slug outside its
 * bundled set, and the `NotesPageIcon` batch reuses it, since `NotesPageIcon` imports the catalog for every
 * `{ type: "icon" }` icon. "Done when" (rendering 50 uncommon icons loads no catalog chunk) expects `catalogLoads`
 * to be 0. The median mount time with the catalog cached is printed, not asserted.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import NotesPageIcon from "$lib/components/notes/pages/NotesPageIcon.svelte";
import ProjectIcon from "$lib/components/projects/ProjectIcon.svelte";
import type * as LucideCatalogModule from "$lib/projects/icons/lucide-catalog.generated";
import { projectAppIconNode } from "$lib/projects/icons/app-icons";
import { settle } from "../bench-kit/ipc";
import { medianTime, reportCount, reportTiming } from "../bench-kit/timer";

const ICON_COUNT = 50;
/** The first uncommon icon's dynamic import evaluates the catalog; every later import reuses it. */
const CATALOG_LOADS_TODAY = 1;
const CATALOG_MODULE = "$lib/projects/icons/lucide-catalog.generated";
/** The bundled fallback icon both components show before their catalog lookup resolves. */
const FALLBACK_ICON = "svg.lucide-icon";

/** Evaluations of the catalog module and the counters of every evaluation, which the test sums. */
const catalogWork = vi.hoisted(() => ({ loads: 0 }));

vi.mock("$lib/projects/icons/lucide-catalog.generated", async (importOriginal) => {
  const actual = await importOriginal<typeof LucideCatalogModule>();
  catalogWork.loads += 1;
  return actual;
});

vi.mock("$lib/stores/projects.svelte", () => {
  const useProjects = () => ({ customEmojis: [] });
  return { useProjects, getProjects: useProjects };
});

vi.mock("$lib/stores/theme.svelte", async () => {
  const { lightTheme } = await import("$lib/themes");
  return { getTheme: () => ({ current: lightTheme }) };
});

/** Lucide slugs outside `ProjectIcon`'s bundled set and the app's own icons, from the end of the catalog. */
async function uncommonSlugs(): Promise<string[]> {
  const catalog = await vi.importActual<typeof LucideCatalogModule>(CATALOG_MODULE);
  return catalog.PROJECT_LUCIDE_ICONS
    .map((icon) => icon.slug)
    .filter((slug) => projectAppIconNode(slug) === null)
    .slice(-ICON_COUNT);
}

type Mounted = ReturnType<typeof mount>;

async function mountAll(render: (target: HTMLElement) => Mounted[]): Promise<{ target: HTMLElement; mounted: Mounted[] }> {
  const target = document.createElement("div");
  document.body.append(target);
  const mounted = render(target);
  flushSync();
  await settle();
  // Until its catalog lookup lands, each icon shows a bundled `@lucide/svelte` fallback, the only `svg.lucide-icon`.
  await vi.waitFor(() => {
    flushSync();
    expect(target.querySelectorAll(FALLBACK_ICON)).toHaveLength(0);
  }, { timeout: 5_000, interval: 5 });
  return { target, mounted };
}

async function unmountAll(rendered: { target: HTMLElement; mounted: Mounted[] }): Promise<void> {
  for (const component of rendered.mounted) await unmount(component);
  rendered.target.remove();
}

describe("PR14: catalog loads for uncommon icons", () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it("loads the whole catalog once per window for 50 uncommon icons", async () => {
    const slugs = await uncommonSlugs();
    expect(slugs).toHaveLength(ICON_COUNT);
    const renderers = {
      ProjectIcon: (target: HTMLElement) =>
        slugs.map((slug) => mount(ProjectIcon, { target, props: { name: `lucide:${slug}` } })),
      NotesPageIcon: (target: HTMLElement) =>
        slugs.map((slug) => mount(NotesPageIcon, { target, props: { icon: { type: "icon", icon: { name: slug } } } })),
    };

    const loadsBy: Record<string, number> = {};
    for (const [name, render] of Object.entries(renderers)) {
      const loadsBefore = catalogWork.loads;
      const rendered = await mountAll(render);
      expect(rendered.target.querySelectorAll("svg")).toHaveLength(ICON_COUNT);
      loadsBy[name] = catalogWork.loads - loadsBefore;
      await unmountAll(rendered);
    }
    const catalogLoads = catalogWork.loads;

    for (const [name, render] of Object.entries(renderers)) {
      const timing = await medianTime(`pr14 ${name} mount of ${ICON_COUNT} uncommon icons, catalog cached`, async () => {
        await unmountAll(await mountAll(render));
      }, { runs: 5, warmup: 1 });
      reportTiming(timing);
    }
    reportCount("pr14 catalog loads for uncommon icons", { catalogLoads, ...loadsBy });

    expect(catalogLoads).toBe(CATALOG_LOADS_TODAY);
    expect(loadsBy).toEqual({ ProjectIcon: CATALOG_LOADS_TODAY, NotesPageIcon: 0 });
  });
});
