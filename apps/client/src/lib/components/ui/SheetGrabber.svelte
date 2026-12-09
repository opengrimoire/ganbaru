<script lang="ts">
  /**
   * Grabber line at the top of a draggable phone sheet, in its own short row above the sheet's header. It bends at
   * the center into an up chevron while `bent`, as the Calendar event panel does when it collapses to a strip.
   */
  let {
    surface = "var(--card)",
    bent = false,
  }: {
    /** Background the sheet paints behind the grabber, which the line's color is mixed from. */
    surface?: string;
    bent?: boolean;
  } = $props();
</script>

<div class="sheet-grabber-block" aria-hidden="true" style:--sheet-grabber-surface={surface}>
  <div class="sheet-grabber" data-bent={bent || undefined}>
    <span class="sheet-grabber-half sheet-grabber-start"></span>
    <span class="sheet-grabber-half sheet-grabber-end"></span>
  </div>
</div>

<style>
  .sheet-grabber-block {
    display: flex;
    align-items: center;
    justify-content: center;
    height: var(--sheet-grabber-block);
    padding-top: 0.25rem;
  }

  /* Two overlapping halves, so the line can bend at its center. */
  .sheet-grabber {
    --grabber-thickness: 0.25rem;
    position: relative;
    width: 2.25rem;
    height: var(--grabber-thickness);
  }

  .sheet-grabber-half {
    position: absolute;
    top: 0;
    width: calc(50% + var(--grabber-thickness) / 2);
    height: 100%;
    border-radius: 9999px;
    background-color: color-mix(in srgb, var(--muted-foreground) 40%, var(--sheet-grabber-surface));
    transition: transform 200ms ease-out;
  }

  .sheet-grabber-start {
    left: 0;
    transform-origin: calc(100% - var(--grabber-thickness) / 2) 50%;
  }

  .sheet-grabber-end {
    right: 0;
    transform-origin: calc(var(--grabber-thickness) / 2) 50%;
  }

  .sheet-grabber[data-bent] .sheet-grabber-start {
    transform: rotate(-20deg);
  }

  .sheet-grabber[data-bent] .sheet-grabber-end {
    transform: rotate(20deg);
  }

  @media (prefers-reduced-motion: reduce) {
    .sheet-grabber-half {
      transition-duration: 0ms;
    }
  }
</style>
