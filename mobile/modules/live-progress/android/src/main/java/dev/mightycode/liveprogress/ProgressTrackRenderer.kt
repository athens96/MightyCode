package dev.mightycode.liveprogress

import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.Icon
import android.os.Build
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

internal data class TrackSegment(
  val weight: Int,
  val color: Int,
)

internal data class TrackMilestone(
  val position: Int,
  val reached: Boolean,
  val current: Boolean,
)

/**
 * One shown plan step (MC-275): `kind` is analyze, work, verify or finish; `state` is done, current or pending. The payload
 * sends at most five of them, with the count of steps left out on each side.
 */
internal data class TrackStep(
  val kind: String,
  val state: String,
)

/**
 * Draws the live card's graphics onto density-scaled bitmaps (MC-285):
 * - the ring with "n/m" (Android 8-15 card header)
 * - the thin bar with one segment per plan step
 * - the step list's state icons
 * - Android 16 `Notification.ProgressStyle` tracker and edge `Icon`s
 */
internal object ProgressTrackRenderer {
  const val COLOR_DONE = "#08804A"
  const val COLOR_ERR = "#D42F22"
  fun isNightMode(context: Context): Boolean {
    val mask = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
    return mask == Configuration.UI_MODE_NIGHT_YES
  }

  fun parseColorOr(hex: String?, fallback: Int): Int {
    if (hex.isNullOrBlank()) return fallback
    return try {
      Color.parseColor(hex)
    } catch (_: IllegalArgumentException) {
      fallback
    }
  }

  fun lighten(color: Int, factor: Float): Int {
    val a = Color.alpha(color)
    val r = (Color.red(color) + (255 - Color.red(color)) * factor).roundToInt().coerceIn(0, 255)
    val g = (Color.green(color) + (255 - Color.green(color)) * factor).roundToInt().coerceIn(0, 255)
    val b = (Color.blue(color) + (255 - Color.blue(color)) * factor).roundToInt().coerceIn(0, 255)
    return Color.argb(a, r, g, b)
  }

  fun withAlpha(color: Int, alphaFraction: Float): Int {
    val a = (255f * alphaFraction.coerceIn(0f, 1f)).roundToInt()
    return Color.argb(a, Color.red(color), Color.green(color), Color.blue(color))
  }

  /** Phases whose own glyph (pause, cross, stop, check) the marker shows instead of the step's kind. */
  private val PHASE_GLYPHS = setOf("waiting", "failed", "stopped", "completed")

  /** The grey of secondary marks (pending steps, hidden-step counts) on a light or a dark shade. */
  fun mutedColor(night: Boolean): Int = if (night) withAlpha(Color.WHITE, 0.55f) else Color.parseColor("#8A94A6")

  /** The empty part of the ring and the bar. */
  private fun railColor(night: Boolean): Int = if (night) withAlpha(Color.WHITE, 0.18f) else Color.parseColor("#DDE1E9")

  /** The card's own background, for colours mixed toward it. */
  private fun surfaceColor(night: Boolean): Int = if (night) Color.parseColor("#20242D") else Color.WHITE

  private fun mix(color: Int, toward: Int, amount: Float): Int {
    val a = amount.coerceIn(0f, 1f)
    fun channel(from: Int, to: Int) = (from + (to - from) * a).roundToInt().coerceIn(0, 255)
    return Color.argb(
      255,
      channel(Color.red(color), Color.red(toward)),
      channel(Color.green(color), Color.green(toward)),
      channel(Color.blue(color), Color.blue(toward)),
    )
  }

  /** The accent as text on the card: darker amber on a light shade (amber text is hard to read on white), lighter on a dark one. */
  fun accentText(context: Context, accentColor: Int, phase: String): Int {
    val night = isNightMode(context)
    if (phase == "waiting" && !night) return Color.parseColor("#B26B00")
    return if (night) lighten(accentColor, 0.35f) else accentColor
  }

  /** The width the card's content gets in the shade (the bar spans it). */
  private fun contentWidthPx(context: Context, density: Float, expanded: Boolean): Int {
    val screenWidthDp = context.resources.displayMetrics.widthPixels / density
    val shadeWidthDp = min(screenWidthDp, 412f)
    val widthDp = if (expanded) (shadeWidthDp - 48f).coerceIn(240f, 364f) else (shadeWidthDp - 68f).coerceIn(220f, 344f)
    return max(1, (widthDp * density).roundToInt())
  }

  /**
   * The header ring: the part of the plan done (`percent`) as an arc in the accent from the top, `text` ("3/7", "62%") in the
   * middle. "⋯" (a run with no steps or percent) gets a short arc only.
   */
  fun renderRing(context: Context, sizeDp: Float, percent: Int, text: String, accentColor: Int, phase: String): Bitmap {
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val night = isNightMode(context)
    val sizePx = max(1, (sizeDp * density).roundToInt())
    val bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val stroke = max(2f * density, sizePx * 0.09f)
    val inset = stroke / 2f + 0.5f * density
    val oval = RectF(inset, inset, sizePx - inset, sizePx - inset)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.STROKE
      strokeWidth = stroke
      strokeCap = Paint.Cap.ROUND
      color = railColor(night)
    }
    canvas.drawArc(oval, 0f, 360f, false, paint)
    val sweep = if (text == "⋯") 90f else 360f * percent.coerceIn(0, 100) / 100f
    if (sweep > 0f) {
      paint.color = accentColor
      // A full ring is a closed circle; a round cap would show as a bump where it meets itself.
      if (sweep >= 360f) {
        paint.strokeCap = Paint.Cap.BUTT
        canvas.drawArc(oval, 0f, 360f, false, paint)
      } else {
        canvas.drawArc(oval, -90f, max(sweep, 4f), false, paint)
      }
    }
    val label = text.ifBlank { "•" }
    val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
      textAlign = Paint.Align.CENTER
      color = accentText(context, accentColor, phase)
      textSize = sizePx * if (label == "⋯") 0.42f else 0.30f
    }
    val room = (sizePx - stroke * 2f) * 0.82f
    val measured = textPaint.measureText(label)
    if (measured > room) textPaint.textSize *= room / measured
    val fm = textPaint.fontMetrics
    canvas.drawText(label, sizePx / 2f, sizePx / 2f - (fm.ascent + fm.descent) / 2f, textPaint)
    return bitmap
  }

  /** Segments thinner than this are not told apart: such a plan draws one plain bar. */
  private const val MIN_SEGMENT_DP = 5f

  /**
   * The thin bar under the header: one segment per plan step (`bar`: d done, c current, p pending) with thin gaps. Done steps
   * are the accent mixed toward the card, the current one the accent with a lighter middle, pending ones the rail grey; a
   * completed run is green all along. With no steps (or too many to tell apart) it is one plain bar filled to `percent`.
   */
  fun renderBar(context: Context, heightDp: Float, expanded: Boolean, bar: String, percent: Int, accentColor: Int, phase: String): Bitmap {
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val night = isNightMode(context)
    val widthPx = contentWidthPx(context, density, expanded)
    val heightPx = max(1, (heightDp * density).roundToInt())
    val bitmap = Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val radius = heightPx / 2f
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    val completed = phase == "completed"
    val doneColor = if (completed) Color.parseColor(COLOR_DONE) else mix(accentColor, surfaceColor(night), 0.45f)
    val count = bar.length
    val gap = (if (count > 12) 1.5f else 2.5f) * density
    val segmentWidth = if (count > 0) (widthPx - gap * (count - 1)) / count else 0f
    if (count == 0 || segmentWidth < MIN_SEGMENT_DP * density) {
      paint.color = railColor(night)
      canvas.drawRoundRect(RectF(0f, 0f, widthPx.toFloat(), heightPx.toFloat()), radius, radius, paint)
      val fill = if (completed) 100 else percent.coerceIn(0, 100)
      if (fill > 0) {
        paint.color = if (completed) doneColor else accentColor
        canvas.drawRoundRect(RectF(0f, 0f, max(heightPx.toFloat(), widthPx * fill / 100f), heightPx.toFloat()), radius, radius, paint)
      }
      return bitmap
    }
    for (i in 0 until count) {
      val left = i * (segmentWidth + gap)
      val rect = RectF(left, 0f, left + segmentWidth, heightPx.toFloat())
      paint.shader = null
      when {
        completed || bar[i] == 'd' -> paint.color = doneColor
        bar[i] == 'c' -> {
          // The current step: the accent with a lighter middle, a still picture of the mockup's moving shine.
          paint.shader = LinearGradient(
            rect.left, 0f, rect.right, 0f,
            intArrayOf(accentColor, lighten(accentColor, 0.38f), accentColor),
            floatArrayOf(0f, 0.5f, 1f),
            Shader.TileMode.CLAMP,
          )
        }
        else -> paint.color = railColor(night)
      }
      canvas.drawRoundRect(rect, radius, radius, paint)
    }
    return bitmap
  }

  /** A step list row's icon: a grey check (done), an accent ring with a dot (current), a grey circle (pending), a red cross (failed). */
  fun renderRowIcon(context: Context, state: String, accentColor: Int): Bitmap {
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val night = isNightMode(context)
    val sizePx = max(1, (14f * density).roundToInt())
    val bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val c = sizePx / 2f
    val r = sizePx / 2f - 1f * density
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      strokeCap = Paint.Cap.ROUND
      strokeJoin = Paint.Join.ROUND
    }
    val muted = mutedColor(night)
    when (state) {
      "done" -> {
        paint.style = Paint.Style.FILL
        paint.color = withAlpha(muted, 0.28f)
        canvas.drawCircle(c, c, r, paint)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1.6f * density
        paint.color = muted
        canvas.drawPath(
          Path().apply {
            moveTo(c - r * 0.45f, c + r * 0.02f)
            lineTo(c - r * 0.12f, c + r * 0.35f)
            lineTo(c + r * 0.48f, c - r * 0.32f)
          },
          paint,
        )
      }
      "current" -> {
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1.8f * density
        paint.color = accentColor
        canvas.drawCircle(c, c, r - 0.4f * density, paint)
        paint.style = Paint.Style.FILL
        canvas.drawCircle(c, c, r * 0.42f, paint)
      }
      "failed" -> {
        paint.style = Paint.Style.FILL
        paint.color = Color.parseColor(COLOR_ERR)
        canvas.drawCircle(c, c, r, paint)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1.6f * density
        paint.color = Color.WHITE
        val d = r * 0.36f
        canvas.drawLine(c - d, c - d, c + d, c + d, paint)
        canvas.drawLine(c + d, c - d, c - d, c + d, paint)
      }
      else -> {
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1.4f * density
        paint.color = withAlpha(muted, 0.8f)
        canvas.drawCircle(c, c, r - 0.4f * density, paint)
      }
    }
    return bitmap
  }

  /**
   * A step kind's glyph inside a node of radius `radius`: magnifier (analyze), pencil (work), shield with a check (verify),
   * flag (finish). `holeColor` is the node's fill, used to cut details out of filled shapes.
   */
  private fun drawKindGlyph(
    canvas: Canvas,
    cx: Float,
    cy: Float,
    radius: Float,
    kind: String,
    color: Int,
    holeColor: Int,
    density: Float,
  ) {
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      this.color = color
      strokeCap = Paint.Cap.ROUND
      strokeJoin = Paint.Join.ROUND
    }
    val r = radius
    when (kind) {
      "analyze" -> {
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = max(1.0f * density, r * 0.17f)
        canvas.drawCircle(cx - r * 0.10f, cy - r * 0.10f, r * 0.30f, paint)
        paint.strokeWidth = max(1.1f * density, r * 0.20f)
        canvas.drawLine(cx + r * 0.12f, cy + r * 0.12f, cx + r * 0.40f, cy + r * 0.40f, paint)
      }
      "verify" -> {
        paint.style = Paint.Style.FILL
        val shield = Path().apply {
          moveTo(cx, cy - r * 0.52f)
          lineTo(cx + r * 0.42f, cy - r * 0.34f)
          lineTo(cx + r * 0.42f, cy + r * 0.02f)
          quadTo(cx + r * 0.38f, cy + r * 0.38f, cx, cy + r * 0.54f)
          quadTo(cx - r * 0.38f, cy + r * 0.38f, cx - r * 0.42f, cy + r * 0.02f)
          lineTo(cx - r * 0.42f, cy - r * 0.34f)
          close()
        }
        canvas.drawPath(shield, paint)
        paint.style = Paint.Style.STROKE
        paint.color = holeColor
        paint.strokeWidth = max(0.8f * density, r * 0.12f)
        canvas.drawPath(
          Path().apply {
            moveTo(cx - r * 0.18f, cy + r * 0.01f)
            lineTo(cx - r * 0.04f, cy + r * 0.15f)
            lineTo(cx + r * 0.20f, cy - r * 0.13f)
          },
          paint,
        )
      }
      "finish" -> {
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = max(0.9f * density, r * 0.14f)
        canvas.drawLine(cx - r * 0.28f, cy - r * 0.46f, cx - r * 0.28f, cy + r * 0.48f, paint)
        paint.style = Paint.Style.FILL
        canvas.drawPath(
          Path().apply {
            moveTo(cx - r * 0.28f, cy - r * 0.46f)
            lineTo(cx + r * 0.42f, cy - r * 0.46f)
            lineTo(cx + r * 0.24f, cy - r * 0.27f)
            lineTo(cx + r * 0.42f, cy - r * 0.08f)
            lineTo(cx - r * 0.28f, cy - r * 0.08f)
            close()
          },
          paint,
        )
      }
      else -> {
        // Pencil: a body and a tip, drawn level and turned 45 degrees.
        paint.style = Paint.Style.FILL
        val save = canvas.save()
        canvas.rotate(-45f, cx, cy)
        val half = r * 0.14f
        canvas.drawRect(cx - r * 0.24f, cy - half, cx + r * 0.50f, cy + half, paint)
        canvas.drawPath(
          Path().apply {
            moveTo(cx - r * 0.30f, cy - half)
            lineTo(cx - r * 0.30f, cy + half)
            lineTo(cx - r * 0.56f, cy)
            close()
          },
          paint,
        )
        canvas.restoreToCount(save)
      }
    }
  }

  private fun drawTrackerGlyph(
    canvas: Canvas,
    cx: Float,
    cy: Float,
    radius: Float,
    phase: String,
    density: Float,
  ) {
    val glyphColor = if (phase == "waiting") Color.parseColor("#2B1B00") else Color.WHITE
    val glyphPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      color = glyphColor
      strokeCap = Paint.Cap.ROUND
      strokeJoin = Paint.Join.ROUND
      strokeWidth = max(1.3f * density, radius * 0.26f)
    }

    when (phase) {
      "completed" -> {
        glyphPaint.style = Paint.Style.STROKE
        val path = Path().apply {
          moveTo(cx - radius * 0.42f, cy + radius * 0.02f)
          lineTo(cx - radius * 0.10f, cy + radius * 0.34f)
          lineTo(cx + radius * 0.44f, cy - radius * 0.30f)
        }
        canvas.drawPath(path, glyphPaint)
      }
      "failed" -> {
        glyphPaint.style = Paint.Style.STROKE
        val d = radius * 0.34f
        canvas.drawLine(cx - d, cy - d, cx + d, cy + d, glyphPaint)
        canvas.drawLine(cx + d, cy - d, cx - d, cy + d, glyphPaint)
      }
      "waiting" -> {
        glyphPaint.style = Paint.Style.FILL
        val barW = radius * 0.22f
        val barH = radius * 0.68f
        val gap = radius * 0.16f
        val corner = barW / 2f
        canvas.drawRoundRect(
          RectF(cx - gap - barW, cy - barH / 2f, cx - gap, cy + barH / 2f),
          corner,
          corner,
          glyphPaint,
        )
        canvas.drawRoundRect(
          RectF(cx + gap, cy - barH / 2f, cx + gap + barW, cy + barH / 2f),
          corner,
          corner,
          glyphPaint,
        )
      }
      "stopped" -> {
        glyphPaint.style = Paint.Style.FILL
        val s = radius * 0.34f
        canvas.drawRoundRect(RectF(cx - s, cy - s, cx + s, cy + s), 1f * density, 1f * density, glyphPaint)
      }
      else -> {
        // Active running: crisp KakaoMap / Uber directional navigation arrow pointing forward
        glyphPaint.style = Paint.Style.FILL
        val path = Path().apply {
          moveTo(cx - radius * 0.26f, cy - radius * 0.42f)
          lineTo(cx + radius * 0.44f, cy)
          lineTo(cx - radius * 0.26f, cy + radius * 0.42f)
          lineTo(cx - radius * 0.10f, cy)
          close()
        }
        canvas.drawPath(path, glyphPaint)
      }
    }
  }

  /**
   * High-DPI tracker `Icon` for Android 16+ `Notification.ProgressStyle.setProgressTrackerIcon`: the current step's kind
   * glyph when there is one, else (and while waiting, failed, stopped or completed) the phase glyph.
   */
  fun renderTrackerIcon(context: Context, accentColor: Int, phase: String, kind: String? = null): Icon? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return null
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val sizePx = max(24, (24f * density).roundToInt())
    val bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val cx = sizePx / 2f
    val cy = sizePx / 2f
    val radius = sizePx * 0.40f

    val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = Color.WHITE
    }
    canvas.drawCircle(cx, cy, radius + 1.6f * density, borderPaint)

    val discPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = accentColor
    }
    canvas.drawCircle(cx, cy, radius, discPaint)
    if (kind != null && phase !in PHASE_GLYPHS) {
      drawKindGlyph(canvas, cx, cy, radius, kind, Color.WHITE, accentColor, density)
    } else {
      drawTrackerGlyph(canvas, cx, cy, radius, phase, density)
    }
    return Icon.createWithBitmap(bitmap)
  }

  /**
   * Android 16 `ProgressStyle` start or end icon saying the track goes on: a "‹" (start) or "›" (end) chevron over a
   * small "+N" for the steps left out on that side.
   */
  fun renderEdgeIcon(context: Context, hidden: Int, start: Boolean): Icon? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M || hidden <= 0) return null
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val sizePx = max(24, (24f * density).roundToInt())
    val bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val color = mutedColor(isNightMode(context))
    val cx = sizePx / 2f
    val chevronCy = sizePx * 0.32f
    val w = sizePx * 0.13f
    val h = sizePx * 0.17f
    val chevron = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.STROKE
      strokeWidth = max(1.6f * density, sizePx * 0.08f)
      strokeCap = Paint.Cap.ROUND
      strokeJoin = Paint.Join.ROUND
      this.color = color
    }
    val tip = if (start) -w else w
    canvas.drawPath(
      Path().apply {
        moveTo(cx - tip, chevronCy - h)
        lineTo(cx + tip, chevronCy)
        lineTo(cx - tip, chevronCy + h)
      },
      chevron,
    )
    val label = "+${min(hidden, 999)}"
    val text = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      textSize = sizePx * 0.36f
      typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
      textAlign = Paint.Align.CENTER
      this.color = color
    }
    val maxWidth = sizePx * 0.96f
    val measured = text.measureText(label)
    if (measured > maxWidth) text.textSize *= maxWidth / measured
    canvas.drawText(label, cx, sizePx * 0.92f, text)
    return Icon.createWithBitmap(bitmap)
  }
}
