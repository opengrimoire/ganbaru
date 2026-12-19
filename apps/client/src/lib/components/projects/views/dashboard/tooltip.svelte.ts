import { getContext, setContext } from "svelte";
import type { Attachment } from "svelte/attachments";

/** One figure in a dashboard tooltip, with the swatch of the mark it describes. */
export interface DashboardTooltipRow {
  label: string;
  value: string;
  /** CSS color of the mark the row describes; rows without one show no swatch. */
  color?: string;
}

/** What a dashboard tooltip reads: a heading and the figures under it. */
export interface DashboardTooltipContent {
  title: string;
  rows: DashboardTooltipRow[];
}

/** Viewport position the tooltip points at: a horizontal center and the vertical span of the mark. */
export interface DashboardTooltipAnchor {
  x: number;
  top: number;
  bottom: number;
}

interface ShownTooltip {
  /** The trigger that showed it, so a late leave from another trigger cannot hide it. */
  owner: symbol;
  anchor: DashboardTooltipAnchor;
  content: DashboardTooltipContent;
}

/** The single tooltip of a dashboard, drawn above every panel so scrolling bodies never clip it. */
export class DashboardTooltip {
  shown = $state<ShownTooltip | null>(null);

  show(owner: symbol, anchor: DashboardTooltipAnchor, content: DashboardTooltipContent): void {
    this.shown = { owner, anchor, content };
  }

  hide(owner: symbol): void {
    if (this.shown?.owner === owner) this.shown = null;
  }

  clear(): void {
    this.shown = null;
  }

  /** Shows the tooltip while the element is hovered or focused; content is read when it opens. */
  trigger(content: () => DashboardTooltipContent | null): Attachment<HTMLElement> {
    return (element) => {
      const owner = Symbol("dashboard-tooltip");
      const show = () => {
        const value = content();
        if (value) this.show(owner, elementAnchor(element), value);
        else this.hide(owner);
      };
      const hide = () => this.hide(owner);
      element.addEventListener("pointerenter", show);
      element.addEventListener("pointerleave", hide);
      element.addEventListener("focus", show);
      element.addEventListener("blur", hide);
      return () => {
        element.removeEventListener("pointerenter", show);
        element.removeEventListener("pointerleave", hide);
        element.removeEventListener("focus", show);
        element.removeEventListener("blur", hide);
        hide();
      };
    };
  }
}

/** The anchor of an element's box in the viewport. */
export function elementAnchor(element: Element): DashboardTooltipAnchor {
  const bounds = element.getBoundingClientRect();
  return { x: bounds.left + bounds.width / 2, top: bounds.top, bottom: bounds.bottom };
}

const KEY = Symbol("dashboard-tooltip");

export function setDashboardTooltip(): DashboardTooltip {
  return setContext(KEY, new DashboardTooltip());
}

export function getDashboardTooltip(): DashboardTooltip {
  const tooltip = getContext<DashboardTooltip | undefined>(KEY);
  if (!tooltip) throw new Error("Dashboard charts must be rendered inside a project dashboard.");
  return tooltip;
}

/** The tooltip's content as one line, for accessible names. */
export function dashboardTooltipText(content: DashboardTooltipContent): string {
  return [content.title, ...content.rows.map((row) => `${row.label} ${row.value}`)].join(", ");
}
