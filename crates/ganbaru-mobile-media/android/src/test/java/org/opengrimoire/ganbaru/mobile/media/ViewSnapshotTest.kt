package org.opengrimoire.ganbaru.mobile.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ViewSnapshotTest {
  private val frame = ViewFrame(left = 0, top = 0, width = 1080, height = 2340)

  @Test
  fun pageUnitsScaleToWindowPixels() {
    val area = snapshotArea(ViewSnapshotRegion(0.0, 50.0, 360.0, 600.0, 360.0), frame, 360)

    assertEquals(SnapshotArea(0, 150, 1080, 1950, 360, 600), area)
  }

  @Test
  fun theWebViewOffsetMovesTheArea() {
    val inset = ViewFrame(left = 10, top = 80, width = 1080, height = 2000)

    val area = snapshotArea(ViewSnapshotRegion(0.0, 0.0, 360.0, 300.0, 360.0), inset, 360)

    assertEquals(SnapshotArea(10, 80, 1090, 980, 360, 300), area)
  }

  @Test
  fun aRegionPastTheWebViewIsCutToIt() {
    val area = snapshotArea(ViewSnapshotRegion(0.0, 600.0, 360.0, 600.0, 360.0), frame, 360)

    assertEquals(SnapshotArea(0, 1800, 1080, 2340, 360, 180), area)
  }

  @Test
  fun aSmallRegionIsNotEnlarged() {
    val area = snapshotArea(ViewSnapshotRegion(0.0, 0.0, 30.0, 30.0, 360.0), frame, 360)

    assertEquals(SnapshotArea(0, 0, 90, 90, 90, 90), area)
  }

  @Test
  fun unusableRegionsGiveNoArea() {
    assertNull(snapshotArea(ViewSnapshotRegion(0.0, 900.0, 360.0, 100.0, 360.0), frame, 360))
    assertNull(snapshotArea(ViewSnapshotRegion(0.0, 0.0, 360.0, 0.0, 360.0), frame, 360))
    assertNull(snapshotArea(ViewSnapshotRegion(0.0, 0.0, 360.0, 600.0, 0.0), frame, 360))
    assertNull(snapshotArea(ViewSnapshotRegion(Double.NaN, 0.0, 360.0, 600.0, 360.0), frame, 360))
    assertNull(snapshotArea(ViewSnapshotRegion(0.0, 0.0, 360.0, 600.0, 360.0), frame, 100_000))
    assertNull(snapshotArea(ViewSnapshotRegion(0.0, 0.0, 1.0, 700.0, 360.0), frame, 360))
  }
}
