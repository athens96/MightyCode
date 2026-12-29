package dev.mightycode.liveprogress

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.view.View
import android.widget.FrameLayout
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import kotlin.math.roundToInt

/**
 * Draws the widget layouts (MC-475, MC-570) to PNG files for a design review: idle with limits off, busy with limits
 * shared, a low limit with an old snapshot, many long tasks, every common size. Runs only when WIDGET_GALLERY names an
 * output folder, e.g.
 * WIDGET_GALLERY=/tmp/gallery ./gradlew :live-progress:testDebugUnitTest --tests '*HomeWidgetGalleryTest*'
 * MC-473: WIDGET_GALLERY_SCALES lists system text sizes to draw as well (e.g. "1,1.1,1.3"); a file drawn above 1x ends
 * in its size ("-x1.1").
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class HomeWidgetGalleryTest {
  private val app: Application get() = RuntimeEnvironment.getApplication()

  private fun data(edit: JSONObject.() -> Unit): HomeSnapshot =
    requireNotNull(HomeSnapshot.decode(JSONObject(widgetFixture()).apply(edit).toString()))

  private fun task(key: String, title: String?, host: String?, waiting: Boolean, kind: String, step: Int = 0, total: Int = 0) =
    JSONObject().put("key", key).put("title", title ?: JSONObject.NULL).put("host", host ?: JSONObject.NULL)
      .put("waiting", waiting).put("kind", kind).apply { if (total > 0) put("step", step).put("total", total) }

  private fun limits(fiveHours: Double, weekly: Double, at: Long, resets: Long) = JSONArray()
    .put(JSONObject().put("label", "Claude").put("period", "5h").put("usedPercent", fiveHours).put("measuredAt", at).put("resetsAt", resets))
    .put(JSONObject().put("label", "Claude").put("period", "7d").put("usedPercent", weekly).put("measuredAt", at)
      .put("resetsAt", at + 3 * 86_400_000L))

  /** Each case with the moment it is drawn at. */
  private val cases: List<Triple<String, HomeSnapshot, Long>> by lazy {
    val at = 1_700_000_000_000L
    listOf(
      Triple("idle", data {
        put("active", 0); put("needsAttention", 0); put("tasks", JSONArray()); put("connected", 1)
        put("quotaState", "private"); put("quotas", JSONArray())
      }, at),
      Triple("busy", data {
        put("active", 4)
        put("quotas", limits(62.0, 38.0, at, at + 83 * 60_000L))
        put(
          "tasks",
          JSONArray()
            .put(task("Busy_000001", "로그인 화면 다크 모드 색 고치기", "MacBook Pro", true, "session", 3, 7))
            .put(task("Busy_000002", "MC-470 릴리즈 노트 네 언어로 쓰기", "MacBook Pro", false, "session", 5, 8))
            .put(task("Busy_000003", "테스트가 통과할 때까지 고치기", "MacBook Pro", false, "loop", 4, 6))
            .put(task("Busy_000004", "주간 사용량 리포트", "Windows PC", false, "bot")),
        )
      }, at),
      Triple("low", data {
        put("active", 2)
        put("quotas", limits(93.0, 79.0, at, at + 63 * 60_000L))
        put(
          "tasks",
          JSONArray()
            .put(task("Low_0000001", "결제 웹훅 재시도 로직 추가", "MacBook Pro", true, "session", 2, 4))
            .put(task("Low_0000002", "테스트가 통과할 때까지 고치기", "MacBook Pro", false, "loop", 9, 14)),
        )
      }, at + 25 * 60_000L),
      Triple("many", data {
        put("active", 14); put("needsAttention", 4); put("connected", 3); put("totalHosts", 4)
        put(
          "tasks",
          JSONArray()
            .put(task("Many_000001", "릴리스 노트 작성과 CI 실패 원인 분석 후 수정 Release notes and CI fix", "Young의 MacBook Pro 16", true, "session"))
            .put(task("Many_000002", "Nightly dependency audit and security report bot", "Windows Build Server", false, "bot"))
            .put(task("Many_000003", "위젯 레이아웃 검증 루프 Widget layout verification loop", "Mac mini", true, "loop"))
            .put(task("Many_000004", null, null, false, "session"))
            .put(task("Many_000005", "Docs", "PC", false, "loop")),
        )
      }, at),
    )
  }

  private val sizes = listOf(110 to 110, 160 to 180, 230 to 110, 250 to 124, 320 to 180, 230 to 250, 359 to 298, 320 to 316, 320 to 440)

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun drawTheGallery() {
    val out = System.getenv("WIDGET_GALLERY")
    assumeTrue(!out.isNullOrBlank())
    val dir = File(out!!).apply { mkdirs() }
    val scales = System.getenv("WIDGET_GALLERY_SCALES")?.split(',')?.mapNotNull { it.trim().toFloatOrNull() } ?: listOf(1f)
    for (locale in listOf("ko-rKR", "en", "ja-rJP")) for (theme in listOf("notnight", "night")) for (scale in scales) {
      RuntimeEnvironment.setQualifiers("$locale-$theme-xhdpi")
      RuntimeEnvironment.setFontScale(scale)
      val suffix = if (scale == 1f) "" else "-x$scale"
      val drawn = mutableListOf<Triple<String, Pair<Int, Int>, Bitmap>>()
      for (style in HomeWidgetViews.STYLES) for ((name, value, at) in cases) for ((width, height) in sizes) {
        if (theme == "night" && name != "busy") continue
        val density = app.resources.displayMetrics.density
        val view = HomeWidgetViews(app, value, at, style).render(height, scale, width).apply(app, FrameLayout(app))
        val w = (width * density).roundToInt()
        val h = (height * density).roundToInt()
        view.measure(View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY))
        view.layout(0, 0, w, h)
        val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(if (theme == "night") Color.rgb(40, 44, 52) else Color.rgb(205, 214, 226))
        view.draw(canvas)
        File(dir, "${locale.take(2)}-$theme-$style-$name-${width}x$height$suffix.png").outputStream().use {
          bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
        drawn += Triple("$style-$name", width to height, bitmap)
      }
      sheet(drawn, theme == "night", "text ${scale}x", File(dir, "sheet-${locale.take(2)}-$theme$suffix.png"))
    }
  }

  /** Every case in a row and every size in a column, each labelled, on one page: the picture a design review looks at. */
  private fun sheet(drawn: List<Triple<String, Pair<Int, Int>, Bitmap>>, night: Boolean, title: String, file: File) {
    val names = drawn.map { it.first }.distinct()
    val columns = sizes.filter { size -> drawn.any { it.second == size } }
    val gap = 24
    val left = 140
    val top = 70
    val widths = columns.map { size -> drawn.filter { it.second == size }.maxOf { it.third.width } }
    val heights = names.map { name -> drawn.filter { it.first == name }.maxOf { it.third.height } }
    val bitmap = Bitmap.createBitmap(left + widths.sum() + gap * columns.size, top + heights.sum() + (gap + 36) * names.size, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    canvas.drawColor(if (night) Color.rgb(24, 26, 31) else Color.rgb(236, 240, 245))
    val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
      color = if (night) Color.rgb(200, 205, 215) else Color.rgb(70, 76, 90)
      textSize = 26f
    }
    canvas.drawText(title, 16f, 40f, paint)
    var y = top
    names.forEachIndexed { row, name ->
      canvas.drawText(name, 16f, y + heights[row] / 2f, paint)
      var x = left
      columns.forEachIndexed { column, size ->
        drawn.firstOrNull { it.first == name && it.second == size }?.let { canvas.drawBitmap(it.third, x.toFloat(), y.toFloat(), null) }
        canvas.drawText("${size.first}x${size.second}", x.toFloat(), y + heights[row] + 28f, paint)
        x += widths[column] + gap
      }
      y += heights[row] + gap + 36
    }
    file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
  }
}
