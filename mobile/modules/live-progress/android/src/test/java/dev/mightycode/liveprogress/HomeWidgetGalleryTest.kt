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
 * Draws the widget to PNG files for a design review: short and long text, few and many tasks, every common size.
 * Runs only when WIDGET_GALLERY names an output folder, e.g.
 * WIDGET_GALLERY=/tmp/gallery ./gradlew :live-progress:testDebugUnitTest --tests '*HomeWidgetGalleryTest*'
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class HomeWidgetGalleryTest {
  private val app: Application get() = RuntimeEnvironment.getApplication()

  private fun data(edit: JSONObject.() -> Unit): HomeSnapshot =
    requireNotNull(HomeSnapshot.decode(JSONObject(widgetFixture()).apply(edit).toString()))

  private fun task(key: String, title: String?, host: String?, waiting: Boolean, kind: String) =
    JSONObject().put("key", key).put("title", title ?: JSONObject.NULL).put("host", host ?: JSONObject.NULL)
      .put("waiting", waiting).put("kind", kind)

  private val cases: List<Pair<String, HomeSnapshot>> by lazy {
    listOf(
      "normal" to data {},
      "few" to data {
        put("active", 1); put("needsAttention", 0); put("cost", 0.42); put("tokens", 3100)
        put("week", JSONArray(listOf(0, 0.3, 0, 1.2, 0, 0.1, 0.42)))
        put("models", JSONArray().put(JSONObject().put("label", "Haiku").put("tokens", 3100).put("cost", 0.42)))
        put("modelCount", 1)
        put("tasks", JSONArray().put(task("Few_1234567", "Fix", "Mac", false, "session")))
      },
      "many" to data {
        put("active", 14); put("needsAttention", 4); put("cost", 1234.56); put("tokens", 98_700_000)
        put("connected", 3); put("totalHosts", 4)
        put(
          "models",
          JSONArray()
            .put(JSONObject().put("label", "Claude Opus 5.5 (1M context)").put("tokens", 70_000_000).put("cost", 1100.2))
            .put(JSONObject().put("label", "GPT-6.3 Codex High Reasoning").put("tokens", 28_700_000).put("cost", 134.36)),
        )
        put("modelCount", 4)
        put(
          "tasks",
          JSONArray()
            .put(task("Many_000001", "릴리스 노트 작성과 CI 실패 원인 분석 후 수정 Release notes and CI fix", "Young의 MacBook Pro 16", true, "session"))
            .put(task("Many_000002", "Nightly dependency audit and security report bot", "Windows Build Server", false, "bot"))
            .put(task("Many_000003", "위젯 레이아웃 검증 루프 Widget layout verification loop", "Mac mini", true, "loop"))
            .put(task("Many_000004", null, null, false, "session"))
            .put(task("Many_000005", "Docs", "PC", false, "loop")),
        )
      },
      "off" to data { put("quotaState", "private"); put("quotas", JSONArray()) },
      "idle" to data { put("active", 0); put("needsAttention", 0); put("tasks", JSONArray()) },
    )
  }

  private val sizes = listOf(230 to 110, 250 to 124, 320 to 180, 230 to 250, 320 to 250, 320 to 316, 320 to 440)

  @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
  fun drawTheGallery() {
    val out = System.getenv("WIDGET_GALLERY")
    assumeTrue(!out.isNullOrBlank())
    val dir = File(out!!).apply { mkdirs() }
    for (locale in listOf("ko-rKR", "en", "ja-rJP")) for (theme in listOf("notnight", "night")) {
      RuntimeEnvironment.setQualifiers("$locale-$theme-xhdpi")
      for ((name, value) in cases) for ((width, height) in sizes) {
        if (theme == "night" && name != "normal" && name != "off") continue
        val density = app.resources.displayMetrics.density
        val view = HomeWidgetViews(app, value, value.updatedAt).render(height, 1f, width).apply(app, FrameLayout(app))
        val w = (width * density).roundToInt()
        val h = (height * density).roundToInt()
        view.measure(View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY))
        view.layout(0, 0, w, h)
        val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(if (theme == "night") Color.rgb(40, 44, 52) else Color.rgb(205, 214, 226))
        view.draw(canvas)
        File(dir, "${locale.take(2)}-$theme-$name-${width}x$height.png").outputStream().use {
          bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
      }
    }
  }
}
