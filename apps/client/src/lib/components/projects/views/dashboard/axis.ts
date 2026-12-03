/** Space between the plot and its edges: room for the x labels below and for hover marks around the lines. */
export const DASHBOARD_PLOT_PAD = { top: 10, right: 8, bottom: 22 } as const;

/** Space between the y labels and the plot. */
export const DASHBOARD_Y_LABEL_GAP = 8;

/** Horizontal room one date label needs, so neighboring labels never touch. */
export const DASHBOARD_DATE_LABEL_SPACING = 72;

/** Half the room a date label needs, used to keep labels at the edges inside the chart. */
const DATE_LABEL_HALF = DASHBOARD_DATE_LABEL_SPACING / 2;

/** How a date label at `x` aligns so it stays within a chart `width` wide. */
export function dashboardDateLabelAnchor(x: number, width: number): "start" | "middle" | "end" {
  if (x - DATE_LABEL_HALF < 0) return "start";
  if (x + DATE_LABEL_HALF > width) return "end";
  return "middle";
}

/** Width of the widest y label, measured once the labels render, so the plot starts right after them. */
export function measureLabelWidth(group: SVGGElement | undefined): number {
  if (!group) return 0;
  return Math.ceil(group.getBBox().width);
}
