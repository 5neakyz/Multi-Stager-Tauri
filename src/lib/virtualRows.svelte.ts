// Windowed rendering for long tables (Database view). Only the rows in view,
// plus a margin, are in the DOM; spacer rows above and below keep the
// scrollbar the right size. Rows must all be the same height (table.grid
// cells don't wrap), which is measured from the first drawn row.

/** Extra rows drawn above and below the visible ones. */
const OVERSCAN = 30;

export class VirtualRows {
  scrollTop = $state(0);
  viewport = $state(0);
  /** Height of one row in px; starts as a guess, measured once drawn. */
  rowHeight = $state(24);

  /** The slice to draw for `total` rows, and the spacer heights around it. */
  window(total: number) {
    const h = this.rowHeight;
    const start = Math.max(0, Math.floor(this.scrollTop / h) - OVERSCAN);
    const end = Math.min(total, Math.ceil((this.scrollTop + this.viewport) / h) + OVERSCAN);
    return { start, end, top: start * h, bottom: Math.max(0, total - end) * h };
  }

  onscroll = (e: Event) => {
    this.scrollTop = (e.currentTarget as HTMLElement).scrollTop;
  };

  /** Svelte action for drawn rows: `use:vr.measure={i === 0}` takes the
   *  real row height from the first one. */
  measure = (node: HTMLElement, first: boolean) => {
    if (!first) return;
    const h = node.getBoundingClientRect().height;
    if (h > 0 && Math.abs(h - this.rowHeight) > 0.5) this.rowHeight = h;
  };
}

/** Shared collator: much faster than `localeCompare` with options per call. */
export const naturalCompare = new Intl.Collator(undefined, { numeric: true }).compare;
