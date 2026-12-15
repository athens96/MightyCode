package dev.mightycode.liveprogress

import android.app.Application
import android.appwidget.AppWidgetManager
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Inflate the same RemoteViews the launcher gets. Intents stay inside Robolectric's fake application. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "en-mdpi")
class HomeWidgetViewsTest {
  private val app: Application get() = RuntimeEnvironment.getApplication()
  private val snapshot = requireNotNull(HomeSnapshot.decode(widgetFixture()))
  private val now = snapshot.updatedAt

  private fun render(height: Int, width: Int = 320): View {
    val scale = app.resources.configuration.fontScale
    val view = HomeWidgetViews(app, snapshot, now).render(height, scale).apply(app, FrameLayout(app))
    view.measure(
      View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
      View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
    )
    view.layout(0, 0, width, height)
    return view
  }

  @Test fun mediumShowsBothModelsLargeAddsRowsAndAllCountsMatch() {
    for ((height, rows) in listOf(110 to 0, 128 to 0, 250 to 2, 288 to 3, 316 to 3)) {
      val view = render(height)
      assertEquals("5", view.findViewById<TextView>(R.id.glance_count).text.toString())
      assertEquals(2, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
      assertEquals(2, view.findViewById<ViewGroup>(R.id.glance_quotas).childCount)
      assertEquals(rows, view.findViewById<ViewGroup>(R.id.glance_rows).childCount)
      val last = view.findViewById<View>(if (rows > 0) R.id.glance_tasks else R.id.glance_usage)
      assertTrue("content exceeds ${height}dp: ${last.bottom}", last.bottom <= height)
    }
  }

  @Test @Config(qualifiers = "ko-rKR-mdpi")
  fun largerTextRetainsTheCountAttentionAndTimestamp() {
    val amount = render(128).findViewById<TextView>(R.id.glance_tokens)
    assertEquals("12.8만", amount.text.toString())
    for (scale in listOf(1f, 1.5f, 2f)) {
      RuntimeEnvironment.setFontScale(scale)
      for (height in listOf(110, 128, 250, 288, 316)) {
        val view = render(height, width = 230)
        val header = view.findViewById<View>(R.id.glance_header)
        val summary = view.findViewById<View>(R.id.glance_summary)
        val timestamp = view.findViewById<TextView>(R.id.glance_time)
        val waiting = view.findViewById<TextView>(R.id.glance_waiting)
        val size = "height=$height, scale=$scale"
        assertTrue(size, header.top >= 0 && summary.bottom <= height)
        assertTrue(size, timestamp.width > 0 && timestamp.layout.getEllipsisCount(0) == 0)
        assertTrue(size, waiting.width > 0 && waiting.text.contains("1"))
        if (waiting.layout.getEllipsisCount(0) > 0) {
          assertTrue(size, waiting.layout.getEllipsisStart(0) > waiting.text.indexOf('1'))
        }
        assertEquals("5", view.findViewById<TextView>(R.id.glance_count).text.toString())
      }
    }
  }

  @Test fun theProviderUpdatesEveryWidgetAndClearsItsPrivateCache() {
    val manager = shadowOf(AppWidgetManager.getInstance(app))
    val ids = manager.createWidgets(MightyHomeWidget::class.java, R.layout.mighty_glance, 2)
    val current = JSONObject(widgetFixture()).put("updatedAt", System.currentTimeMillis()).toString()
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    for (id in ids) {
      val view = manager.getViewFor(id)
      assertEquals("5", view.findViewById<TextView>(R.id.glance_count).text.toString())
    }
    val cache = app.noBackupFilesDir.resolve("mighty-glance-v1.json")
    assertFalse(cache.readText().contains("not-for-the-widget"))
    assertFalse(MightyHomeWidget.setSnapshot(app, "{"))
    assertFalse(cache.exists())
    assertTrue(MightyHomeWidget.setSnapshot(app, current))
    assertTrue(MightyHomeWidget.setSnapshot(app, null))
    assertFalse(cache.exists())
    for (id in ids) {
      assertEquals(View.GONE, manager.getViewFor(id).findViewById<View>(R.id.glance_summary).visibility)
    }
  }

  @Test fun linksAreReadOnlyAndBoundToTheApp() {
    val view = render(316)
    val links = mapOf(
      R.id.glance_more to "mightycode://glance",
      R.id.glance_usage to "mightycode://glance?view=usage",
      R.id.glance_task to "mightycode://glance?task=AB_123456789",
    )
    for ((id, expected) in links) {
      assertTrue(view.findViewById<View>(id).performClick())
      val intent = shadowOf(app).nextStartedActivity
      assertEquals(app.packageName, intent.`package`)
      assertEquals(expected, intent.dataString)
    }
  }

  @Test fun launcherReapplicationDropsStaleAndRevokedInformation() {
    val view = render(316)
    val rows = view.findViewById<ViewGroup>(R.id.glance_rows)
    assertEquals(3, rows.childCount)
    HomeWidgetViews(app, snapshot, now + 3_600_000).render(316, 1f).reapply(app, view)
    assertEquals(0, rows.childCount)
    assertEquals(0, view.findViewById<ViewGroup>(R.id.glance_quotas).childCount)
    assertEquals(2, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
    HomeWidgetViews(app, null, now).render(316, 1f).reapply(app, view)
    assertEquals(View.GONE, view.findViewById<View>(R.id.glance_summary).visibility)
    assertEquals(View.GONE, view.findViewById<View>(R.id.glance_connected).visibility)
    assertEquals(0, view.findViewById<ViewGroup>(R.id.glance_models).childCount)
    assertEquals(View.VISIBLE, view.findViewById<View>(R.id.glance_empty).visibility)
  }
}
