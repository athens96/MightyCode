package dev.mightycode.liveprogress

import android.graphics.Color
import org.json.JSONArray
import org.json.JSONObject

internal data class StepRow(val label: String, val state: String)

internal data class CardAction(val id: String, val title: String)

/** What a card's buttons act on (ids only; passed to the button's headless task). */
internal data class CardTarget(
  val storageId: String,
  val sessionId: String,
  val requestId: String,
  val runId: String,
  val buttons: String,
)

/** The words the module shows by itself, in the phone's language. */
internal data class CardTexts(
  val stopPrompt: String,
  val stopConfirm: String,
  val stopCancel: String,
  val sending: String,
  val failed: String,
  /** A group summary's title (MC-306): "작업 {count}개", and " · 확인 필요 {count}" while cards wait. */
  val groupTasks: String,
  val groupAttention: String,
  /** The digest Live Update (MC-312): "작업 {count}개 진행 중", and its chip "{count}개" or "확인 {count}". */
  val digestTitle: String = "",
  val digestChip: String = "",
  val digestChipAttention: String = "",
  /** The board (MC-569): "답 필요 {count}", "진행 {count}", "완료 {count}", "실패 {count}", "외 {count}개". */
  val boardWaiting: String = "",
  val boardRunning: String = "",
  val boardDone: String = "",
  val boardFailed: String = "",
  val boardMore: String = "",
)

/**
 * How a shown card differs from what the app last sent, set by its buttons:
 * - `confirm`: "멈출까요?" with 멈추기·취소 until `until` (epoch ms)
 * - `busy`: a button's request is on its way (no buttons but 열기)
 * - `outcome`: `text` says what happened; the buttons stay only with `keepActions`
 * The app's next update for the card drops it.
 */
internal data class CardOverride(
  val mode: String,
  val text: String = "",
  val until: Long = 0L,
  val keepActions: Boolean = false,
) {
  fun toJson(): String = JSONObject()
    .put("mode", mode)
    .put("text", text)
    .put("until", until)
    .put("keepActions", keepActions)
    .toString()

  companion object {
    const val CONFIRM = "confirm"
    const val BUSY = "busy"
    const val OUTCOME = "outcome"

    fun fromJson(raw: String?): CardOverride? {
      if (raw.isNullOrBlank()) return null
      return try {
        val o = JSONObject(raw)
        CardOverride(o.optString("mode"), o.optString("text"), o.optLong("until"), o.optBoolean("keepActions"))
      } catch (_: Throwable) {
        null
      }
    }
  }
}

/** One live card as the app sent it (`NativeLiveProgressPayload` in live-progress-native.ts). */
internal class LiveCard(val raw: Map<String, Any?>) {
  companion object {
    private const val DEFAULT_TAG = "mighty-live"
    private const val DEFAULT_CHANNEL = "live"
    private const val DEFAULT_ACCENT = "#2A5FEE"
    private val ROW_STATES = setOf("done", "current", "pending", "failed")
    /** Typed text answers this button (`RemoteInput`). */
    const val ANSWER_TEXT = "answerText"
    const val BOARD = "board"
    private val ACTION_IDS = setOf("stop", "stopConfirm", "stopCancel", "allow", "deny", "once", "always", "retry", "open", "result", "next", "option0", "option1", "option2", "answerText")
    private const val MAX_ROWS = 4
    private const val MAX_BAR = 24
    private const val MAX_FILES = 3

    /** A payload stored with a shown card (its extras) back as the map the app sent. */
    fun fromJson(raw: String?): LiveCard? {
      if (raw.isNullOrBlank()) return null
      return try {
        @Suppress("UNCHECKED_CAST")
        LiveCard(unwrap(JSONObject(raw)) as Map<String, Any?>)
      } catch (_: Throwable) {
        null
      }
    }

    private fun unwrap(value: Any?): Any? = when (value) {
      is JSONObject -> value.keys().asSequence().associateWith { unwrap(value.opt(it)) }
      is JSONArray -> (0 until value.length()).map { unwrap(value.opt(it)) }
      JSONObject.NULL -> null
      else -> value
    }
  }

  fun toJson(): String = JSONObject(raw).toString()

  private fun str(key: String): String = raw[key] as? String ?: ""
  private fun int(key: String, min: Int, max: Int, fallback: Int = 0): Int =
    ((raw[key] as? Number)?.toInt() ?: fallback).coerceIn(min, max)
  private fun bool(key: String, fallback: Boolean): Boolean = raw[key] as? Boolean ?: fallback
  private fun map(key: String): Map<*, *> = raw[key] as? Map<*, *> ?: emptyMap<String, Any?>()
  private fun list(key: String): List<*> = raw[key] as? List<*> ?: emptyList<Any?>()

  /** MC-569: `board` puts every task on one card; anything else is a card each. */
  val layout: String get() = str("layout")
  fun withLayout(layout: String): LiveCard = LiveCard(raw + ("layout" to layout))

  val id: String get() = str("id")
  val tag: String get() = str("tag").ifBlank { DEFAULT_TAG }
  val channelId: String get() = str("channelId").ifBlank { DEFAULT_CHANNEL }
  val title: String get() = str("title").ifBlank { str("statusLine") }
  val statusLine: String get() = str("statusLine")
  val contentLine: String get() = str("contentLine")
  val subText: String get() = str("subText")
  val shortCriticalText: String get() = str("shortCriticalText")
  val percent: Int get() = int("percent", 0, 100)
  /** The marker's place on the drawn track (relative to the shown steps); an older payload has only `percent`. */
  val trackPercent: Int get() = int("trackPercent", 0, 100, percent)
  val phase: String get() = str("phase").ifBlank { "working" }
  val accentColor: Int get() = ProgressTrackRenderer.parseColorOr(str("accentColor"), Color.parseColor(DEFAULT_ACCENT))
  val startedAtMs: Long get() = (raw["startedAtMs"] as? Number)?.toLong() ?: 0L
  val ongoing: Boolean get() = bool("ongoing", false)
  val timeoutAfterMs: Long get() = ((raw["timeoutAfterMs"] as? Number)?.toLong() ?: 0L).coerceIn(0L, 30L * 60_000L)
  val onlyAlertOnce: Boolean get() = bool("onlyAlertOnce", true)
  val autoCancel: Boolean get() = bool("autoCancel", !ongoing)
  val requestPromotedOngoing: Boolean get() = bool("requestPromotedOngoing", ongoing)
  val groupId: String get() = str("groupId").ifBlank { "mightycode:live" }
  val sortKey: String get() = str("sortKey").ifBlank { "1-live" }
  val deepLink: String get() = str("deepLink")

  // MC-285: an older app sends none of these; the card then falls back to the title and the phase.
  val stepTitle: String get() = str("stepTitle").ifBlank { statusLine.ifBlank { title } }
  val ringText: String get() = str("ringText").ifBlank { str("progressText") }
  val ringPercent: Int get() = int("ringPercent", 0, 100, percent)
  val bar: String get() = str("bar").takeIf { s -> s.length <= MAX_BAR && s.all { it in "dcpf" } } ?: ""
  val moreText: String get() = str("moreText")
  val resultLine: String get() = str("resultLine")
  val question: String get() = str("question")
  val changedMore: Int get() = int("changedMore", 0, 9_999)
  val changedFiles: List<String> get() = list("changedFiles").mapNotNull { (it as? String)?.takeIf(String::isNotBlank) }.take(MAX_FILES)

  val stepRows: List<StepRow>
    get() = list("stepRows").mapNotNull { item ->
      val m = item as? Map<*, *> ?: return@mapNotNull null
      val label = (m["label"] as? String)?.takeIf(String::isNotBlank) ?: return@mapNotNull null
      StepRow(label, (m["state"] as? String)?.takeIf { it in ROW_STATES } ?: "pending")
    }.take(MAX_ROWS)

  val actions: List<CardAction>
    get() = list("actions").mapNotNull { item ->
      val m = item as? Map<*, *> ?: return@mapNotNull null
      val id = (m["id"] as? String)?.takeIf { it in ACTION_IDS } ?: return@mapNotNull null
      val title = (m["title"] as? String)?.takeIf(String::isNotBlank) ?: return@mapNotNull null
      CardAction(id, title)
    }

  val target: CardTarget
    get() {
      val t = map("target")
      fun s(key: String) = t[key] as? String ?: ""
      return CardTarget(s("storageId"), s("sessionId"), s("requestId"), s("runId"), s("buttons"))
    }

  val texts: CardTexts
    get() {
      val t = map("texts")
      fun s(key: String) = t[key] as? String ?: ""
      return CardTexts(
        s("stopPrompt"), s("stopConfirm"), s("stopCancel"), s("sending"), s("failed"), s("groupTasks"), s("groupAttention"),
        s("digestTitle"), s("digestChip"), s("digestChipAttention"),
        s("boardWaiting"), s("boardRunning"), s("boardDone"), s("boardFailed"), s("boardMore"),
      )
    }

  val segments: List<TrackSegment>
    get() = list("segments").mapNotNull { item ->
      val m = item as? Map<*, *> ?: return@mapNotNull null
      val weight = (m["weight"] as? Number)?.toInt() ?: return@mapNotNull null
      val color = ProgressTrackRenderer.parseColorOr(m["color"] as? String, Color.parseColor(DEFAULT_ACCENT))
      if (weight > 0) TrackSegment(weight, color) else null
    }
}
