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
import kotlin.math.ceil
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
 * Renders Uber / KakaoMap-grade progress graphics onto density-scaled bitmaps:
 * - Segmented horizontal route line with milestone stops and a moving directional tracker puck
 * - Crisp rounded status badge pill with live dot
 * - Android 16 `Notification.ProgressStyle` tracker `Icon`
 */
internal object ProgressTrackRenderer {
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

  fun renderTrackBitmap(
    context: Context,
    percent: Int,
    phase: String,
    accentColor: Int,
    trackColor: Int,
    segments: List<TrackSegment>,
    milestones: List<TrackMilestone>,
    expanded: Boolean,
  ): Bitmap {
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val night = isNightMode(context)
    val screenWidthDp = context.resources.displayMetrics.widthPixels / density
    val shadeWidthDp = min(screenWidthDp, 412f)
    val widthDp = if (expanded) {
      (shadeWidthDp - 48f).coerceIn(240f, 364f)
    } else {
      (shadeWidthDp - 68f).coerceIn(220f, 344f)
    }
    val heightDp = if (expanded) 24f else 15f
    val widthPx = max(1, (widthDp * density).roundToInt())
    val heightPx = max(1, (heightDp * density).roundToInt())

    val bitmap = Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)

    val clamped = percent.coerceIn(0, 100)
    val puckRadius = (if (expanded) 7.0f else 4.8f) * density
    val glowRadius = puckRadius + (if (expanded) 3.0f else 1.8f) * density
    val padX = glowRadius + 1f * density
    val startX = padX
    val endX = widthPx - padX
    val span = max(1f, endX - startX)
    val centerY = heightPx / 2f
    val trackHeight = (if (expanded) 5.0f else 3.6f) * density
    val trackRadius = trackHeight / 2f
    val progressX = startX + span * (clamped / 100f)

    // 1. Subtle remaining rail background (adapts to dark/light shade)
    val railColor = if (trackColor != 0) {
      if (night) withAlpha(Color.WHITE, 0.16f) else trackColor
    } else {
      if (night) withAlpha(Color.WHITE, 0.16f) else Color.parseColor("#DDE1E9")
    }
    val railPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = railColor
    }
    val fullTrackRect = RectF(startX, centerY - trackRadius, endX, centerY + trackRadius)
    canvas.drawRoundRect(fullTrackRect, trackRadius, trackRadius, railPaint)

    // 2. Filled active route line up to current progress position
    val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
    }
    val totalWeight = segments.sumOf { max(0, it.weight) }
    if (clamped > 0) {
      if (segments.size > 1 && totalWeight > 0) {
        // Multi-segment Uber route line clipped to [startX, progressX]
        val save = canvas.save()
        val clipPath = Path().apply {
          addRoundRect(
            RectF(startX, centerY - trackRadius, max(startX + trackHeight, progressX), centerY + trackRadius),
            trackRadius,
            trackRadius,
            Path.Direction.CW,
          )
        }
        canvas.clipPath(clipPath)
        var cursorX = startX
        val gap = (if (expanded) 1.5f else 1.0f) * density
        for ((idx, seg) in segments.withIndex()) {
          if (seg.weight <= 0) continue
          val segWidth = span * (seg.weight.toFloat() / totalWeight.toFloat())
          val segEnd = min(endX, cursorX + segWidth)
          val drawRight = if (idx < segments.lastIndex) max(cursorX, segEnd - gap) else segEnd
          fillPaint.shader = null
          fillPaint.color = seg.color
          canvas.drawRect(cursorX, centerY - trackRadius, drawRight, centerY + trackRadius, fillPaint)
          cursorX = segEnd
        }
        canvas.restoreToCount(save)
      } else {
        // Smooth single-route active beam with bright leading tip
        val fillRight = max(startX + trackHeight, progressX)
        fillPaint.shader = LinearGradient(
          startX,
          centerY,
          fillRight,
          centerY,
          accentColor,
          lighten(accentColor, if (night) 0.28f else 0.18f),
          Shader.TileMode.CLAMP,
        )
        canvas.drawRoundRect(
          RectF(startX, centerY - trackRadius, fillRight, centerY + trackRadius),
          trackRadius,
          trackRadius,
          fillPaint,
        )
      }
    }

    // 3. Milestone waypoints along the route line
    val surfaceColor = if (night) Color.parseColor("#1B2233") else Color.WHITE
    val unreachedDotColor = if (night) withAlpha(Color.WHITE, 0.32f) else Color.parseColor("#B6BFCF")
    val milestoneOuterR = (if (expanded) 3.8f else 2.8f) * density
    val milestoneInnerR = (if (expanded) 1.6f else 1.2f) * density
    val nodePaint = Paint(Paint.ANTI_ALIAS_FLAG)
    for (milestone in milestones) {
      val pos = milestone.position.coerceIn(0, 100)
      val mx = startX + span * (pos / 100f)
      // Skip drawing a static dot right under the moving tracker puck
      if (kotlin.math.abs(mx - progressX) < puckRadius * 1.15f) continue
      if (milestone.reached) {
        nodePaint.style = Paint.Style.FILL
        nodePaint.color = surfaceColor
        canvas.drawCircle(mx, centerY, milestoneOuterR + 0.8f * density, nodePaint)
        nodePaint.color = accentColor
        canvas.drawCircle(mx, centerY, milestoneOuterR, nodePaint)
        nodePaint.color = surfaceColor
        canvas.drawCircle(mx, centerY, milestoneInnerR, nodePaint)
      } else {
        nodePaint.style = Paint.Style.FILL
        nodePaint.color = surfaceColor
        canvas.drawCircle(mx, centerY, milestoneOuterR, nodePaint)
        nodePaint.style = Paint.Style.STROKE
        nodePaint.strokeWidth = 1.4f * density
        nodePaint.color = unreachedDotColor
        canvas.drawCircle(mx, centerY, milestoneOuterR - 0.5f * density, nodePaint)
      }
    }

    // 4. Moving Uber/KakaoMap tracker puck right at progressX
    val glowPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = withAlpha(accentColor, if (night) 0.34f else 0.24f)
    }
    canvas.drawCircle(progressX, centerY, glowRadius, glowPaint)

    val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = surfaceColor
    }
    canvas.drawCircle(progressX, centerY, puckRadius + 1.6f * density, borderPaint)

    val puckPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = accentColor
    }
    canvas.drawCircle(progressX, centerY, puckRadius, puckPaint)

    drawTrackerGlyph(canvas, progressX, centerY, puckRadius, phase, density)

    return bitmap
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

  /** High-DPI tracker `Icon` for Android 16+ `Notification.ProgressStyle.setProgressTrackerIcon`. */
  fun renderTrackerIcon(context: Context, accentColor: Int, phase: String): Icon? {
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
    drawTrackerGlyph(canvas, cx, cy, radius, phase, density)
    return Icon.createWithBitmap(bitmap)
  }

  /** Renders a crisp, rounded status pill badge (e.g., "● 작업 중") with guaranteed cross-OEM contrast. */
  fun renderBadgePill(
    context: Context,
    label: String,
    accentColor: Int,
    phase: String,
    expanded: Boolean,
  ): Bitmap {
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val safeLabel = label.trim().ifEmpty { "•" }
    val textSizePx = (if (expanded) 11f else 9.5f) * density
    val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      textSize = textSizePx
      typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
      color = if (phase == "waiting") Color.parseColor("#2B1B00") else Color.WHITE
    }
    val textWidth = textPaint.measureText(safeLabel)
    val dotRadius = (if (expanded) 2.5f else 2.0f) * density
    val padH = (if (expanded) 7.5f else 6.0f) * density
    val dotGap = 4.0f * density
    val heightPx = max(1, ((if (expanded) 20f else 16f) * density).roundToInt())
    val widthPx = max(heightPx, ceil(padH * 2f + dotRadius * 2f + dotGap + textWidth).toInt())

    val bitmap = Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)

    val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = accentColor
    }
    val pillRadius = heightPx / 2f
    canvas.drawRoundRect(RectF(0f, 0f, widthPx.toFloat(), heightPx.toFloat()), pillRadius, pillRadius, bgPaint)

    // Subtle pulsing-style live indicator dot inside the pill
    val dotCx = padH + dotRadius
    val dotCy = heightPx / 2f
    val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = if (phase == "waiting") Color.parseColor("#2B1B00") else withAlpha(Color.WHITE, 0.92f)
    }
    canvas.drawCircle(dotCx, dotCy, dotRadius, dotPaint)

    val fm = textPaint.fontMetrics
    val textBaseline = heightPx / 2f - (fm.ascent + fm.descent) / 2f
    canvas.drawText(safeLabel, dotCx + dotRadius + dotGap, textBaseline, textPaint)

    return bitmap
  }
}
