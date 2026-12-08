package dev.mightycode.liveprogress

import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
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
 * One shown plan step (MC-275): `kind` is analyze, work, verify or finish; `state` is done, current or pending. The payload
 * sends at most five of them, with the count of steps left out on each side.
 */
internal data class TrackStep(
  val kind: String,
  val state: String,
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

  /** Phases whose own glyph (pause, cross, stop, check) the marker shows instead of the step's kind. */
  private val PHASE_GLYPHS = setOf("waiting", "failed", "stopped", "completed")

  fun renderTrackBitmap(
    context: Context,
    percent: Int,
    phase: String,
    accentColor: Int,
    trackColor: Int,
    segments: List<TrackSegment>,
    milestones: List<TrackMilestone>,
    expanded: Boolean,
    steps: List<TrackStep> = emptyList(),
    hiddenBefore: Int = 0,
    hiddenAfter: Int = 0,
  ): Bitmap {
    if (steps.isNotEmpty()) {
      return renderStepTrack(context, phase, accentColor, trackColor, segments, steps, hiddenBefore, hiddenAfter, expanded)
    }
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val night = isNightMode(context)
    val heightDp = if (expanded) EXPANDED_HEIGHT_DP else COLLAPSED_HEIGHT_DP
    val widthPx = trackWidthPx(context, density, expanded)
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

  /** The grey of secondary marks (the hidden-step chevrons and counts) on a light or a dark shade. */
  private fun mutedColor(night: Boolean): Int = if (night) withAlpha(Color.WHITE, 0.55f) else Color.parseColor("#8A94A6")

  private const val COLLAPSED_HEIGHT_DP = 18f
  private const val EXPANDED_HEIGHT_DP = 24f

  private fun trackWidthPx(context: Context, density: Float, expanded: Boolean): Int {
    val screenWidthDp = context.resources.displayMetrics.widthPixels / density
    val shadeWidthDp = min(screenWidthDp, 412f)
    val widthDp = if (expanded) {
      (shadeWidthDp - 48f).coerceIn(240f, 364f)
    } else {
      (shadeWidthDp - 68f).coerceIn(220f, 344f)
    }
    return max(1, (widthDp * density).roundToInt())
  }

  /**
   * The track of a run with plan steps: a node per shown step on a rail, each with a glyph for its kind (magnifier: analyze,
   * pencil: work, shield: verify, flag: finish). Done nodes are filled with their segment colour and a white glyph, the
   * current node is larger with a glow (the phase glyph while waiting, failed or stopped), pending nodes are outlined grey.
   * Steps left out show as a faded dashed rail with "‹ +N" on the left or "+N ›" on the right.
   */
  private fun renderStepTrack(
    context: Context,
    phase: String,
    accentColor: Int,
    trackColor: Int,
    segments: List<TrackSegment>,
    steps: List<TrackStep>,
    hiddenBefore: Int,
    hiddenAfter: Int,
    expanded: Boolean,
  ): Bitmap {
    val density = context.resources.displayMetrics.density.coerceAtLeast(1f)
    val night = isNightMode(context)
    val widthPx = trackWidthPx(context, density, expanded)
    val heightPx = max(1, ((if (expanded) EXPANDED_HEIGHT_DP else COLLAPSED_HEIGHT_DP) * density).roundToInt())
    val bitmap = Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)

    val centerY = heightPx / 2f
    val nodeR = (if (expanded) 6.2f else 4.7f) * density
    val currentR = (if (expanded) 8.0f else 6.1f) * density
    val glowR = currentR + (if (expanded) 2.4f else 1.6f) * density
    val padX = glowR + 0.5f * density
    val railHeight = (if (expanded) 3.2f else 2.6f) * density

    val surfaceColor = if (night) Color.parseColor("#1B2233") else Color.WHITE
    val railColor = if (night) withAlpha(Color.WHITE, 0.16f) else if (trackColor != 0) trackColor else Color.parseColor("#DDE1E9")
    val mutedColor = mutedColor(night)
    val pendingStroke = if (night) withAlpha(Color.WHITE, 0.32f) else Color.parseColor("#B6BFCF")
    val pendingGlyph = if (night) withAlpha(Color.WHITE, 0.45f) else Color.parseColor("#9AA3B2")

    // The ends: "‹ +N" and "+N ›" with a dashed stub of rail toward the first and last node.
    val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      textSize = (if (expanded) 10f else 8.5f) * density
      typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
      color = mutedColor
    }
    val chevronW = (if (expanded) 3.6f else 3.0f) * density
    val chevronH = (if (expanded) 3.6f else 3.0f) * density
    val labelGap = 2.0f * density
    val stubLen = (if (expanded) 12f else 9f) * density
    fun sideWidth(hidden: Int): Float =
      if (hidden > 0) chevronW + labelGap + labelPaint.measureText("+$hidden") + labelGap + stubLen else 0f
    val leftSide = sideWidth(hiddenBefore)
    val rightSide = sideWidth(hiddenAfter)
    val nodesStart = padX + leftSide
    val nodesEnd = max(nodesStart, widthPx - padX - rightSide)
    val count = steps.size
    fun nodeX(i: Int): Float =
      if (count <= 1) (nodesStart + nodesEnd) / 2f else nodesStart + (nodesEnd - nodesStart) * (i.toFloat() / (count - 1))

    val chevronPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.STROKE
      strokeWidth = 1.4f * density
      strokeCap = Paint.Cap.ROUND
      strokeJoin = Paint.Join.ROUND
      color = mutedColor
    }
    val stubPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.STROKE
      strokeWidth = railHeight * 0.8f
      strokeCap = Paint.Cap.ROUND
      color = withAlpha(mutedColor, 0.55f)
      pathEffect = DashPathEffect(floatArrayOf(2.2f * density, 2.2f * density), 0f)
    }
    val fm = labelPaint.fontMetrics
    val baseline = centerY - (fm.ascent + fm.descent) / 2f
    if (hiddenBefore > 0) {
      val x = padX
      canvas.drawPath(
        Path().apply {
          moveTo(x + chevronW, centerY - chevronH)
          lineTo(x, centerY)
          lineTo(x + chevronW, centerY + chevronH)
        },
        chevronPaint,
      )
      val textX = x + chevronW + labelGap
      canvas.drawText("+$hiddenBefore", textX, baseline, labelPaint)
      val stubStart = textX + labelPaint.measureText("+$hiddenBefore") + labelGap
      canvas.drawLine(stubStart, centerY, nodeX(0), centerY, stubPaint)
    }
    if (hiddenAfter > 0) {
      val x = widthPx - padX
      canvas.drawPath(
        Path().apply {
          moveTo(x - chevronW, centerY - chevronH)
          lineTo(x, centerY)
          lineTo(x - chevronW, centerY + chevronH)
        },
        chevronPaint,
      )
      val label = "+$hiddenAfter"
      val textX = x - chevronW - labelGap - labelPaint.measureText(label)
      canvas.drawText(label, textX, baseline, labelPaint)
      canvas.drawLine(nodeX(count - 1), centerY, textX - labelGap, centerY, stubPaint)
    }

    // The rail between the nodes, coloured up to each done step.
    fun doneColor(i: Int): Int = if (segments.size == count) segments[i].color else accentColor
    val railPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
      style = Paint.Style.FILL
      color = railColor
    }
    if (count > 1) {
      canvas.drawRoundRect(
        RectF(nodeX(0), centerY - railHeight / 2f, nodeX(count - 1), centerY + railHeight / 2f),
        railHeight / 2f,
        railHeight / 2f,
        railPaint,
      )
      for (i in 0 until count - 1) {
        if (steps[i].state != "done") continue
        railPaint.color = doneColor(i)
        canvas.drawRect(nodeX(i), centerY - railHeight / 2f, nodeX(i + 1), centerY + railHeight / 2f, railPaint)
      }
    }

    val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    for ((i, step) in steps.withIndex()) {
      val cx = nodeX(i)
      when (step.state) {
        "done" -> {
          val fill = doneColor(i)
          paint.style = Paint.Style.FILL
          paint.color = surfaceColor
          canvas.drawCircle(cx, centerY, nodeR + 1.0f * density, paint)
          paint.color = fill
          canvas.drawCircle(cx, centerY, nodeR, paint)
          drawKindGlyph(canvas, cx, centerY, nodeR, step.kind, Color.WHITE, fill, density)
        }
        "current" -> {
          paint.style = Paint.Style.FILL
          paint.color = withAlpha(accentColor, if (night) 0.34f else 0.24f)
          canvas.drawCircle(cx, centerY, glowR, paint)
          paint.color = surfaceColor
          canvas.drawCircle(cx, centerY, currentR + 1.4f * density, paint)
          paint.color = accentColor
          canvas.drawCircle(cx, centerY, currentR, paint)
          if (phase in PHASE_GLYPHS) {
            drawTrackerGlyph(canvas, cx, centerY, currentR, phase, density)
          } else {
            drawKindGlyph(canvas, cx, centerY, currentR, step.kind, Color.WHITE, accentColor, density)
          }
        }
        else -> {
          paint.style = Paint.Style.FILL
          paint.color = surfaceColor
          canvas.drawCircle(cx, centerY, nodeR, paint)
          paint.style = Paint.Style.STROKE
          paint.strokeWidth = 1.3f * density
          paint.color = pendingStroke
          canvas.drawCircle(cx, centerY, nodeR - 0.65f * density, paint)
          drawKindGlyph(canvas, cx, centerY, nodeR, step.kind, pendingGlyph, surfaceColor, density)
        }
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
