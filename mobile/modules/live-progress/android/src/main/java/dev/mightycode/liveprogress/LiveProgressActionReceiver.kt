package dev.mightycode.liveprogress

import android.app.AlarmManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import com.facebook.react.HeadlessJsTaskService

/**
 * A live card's buttons (MC-285), the openers aside. 멈추기 and 취소 change the card itself (the 멈출까요? card ends on 취소,
 * the app's next update or after `CONFIRM_MS`); the confirmed stop, the answers and 다시 시도 start the headless JS task
 * (`LiveProgressActionService`), which asks the host and then shows what happened. Not exported: only the card's own
 * PendingIntents reach it.
 */
class LiveProgressActionReceiver : BroadcastReceiver() {
  companion object {
    const val EXTRA_CARD = "cardId"
    const val EXTRA_TAG = "tag"
    const val EXTRA_ACTION = "action"
    /** What was typed after 직접 쓰기 (the `RemoteInput`'s key, and the JS task's). */
    const val EXTRA_TEXT = "text"
    /** How long the 멈출까요? card waits for the second tap. */
    private const val CONFIRM_MS = 15_000L
    /** Longer than the task's own limit (`LiveProgressActionService`), so a slow answer still lands first. */
    private const val BUSY_MS = 50_000L

    internal fun pendingIntent(context: Context, card: LiveCard, action: String): PendingIntent {
      val target = card.target
      val intent = Intent(context, LiveProgressActionReceiver::class.java).apply {
        setPackage(context.packageName)
        putExtra(EXTRA_CARD, card.id)
        putExtra(EXTRA_TAG, card.tag)
        putExtra(EXTRA_ACTION, action)
        putExtra("storageId", target.storageId)
        putExtra("sessionId", target.sessionId)
        putExtra("requestId", target.requestId)
        putExtra("runId", target.runId)
        putExtra("buttons", target.buttons)
      }
      // The system writes the typed text into the intent, so that one is mutable (it is explicit and stays in this app).
      val mutability = when {
        action == LiveCard.ANSWER_TEXT -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.M -> PendingIntent.FLAG_IMMUTABLE
        else -> 0
      }
      return PendingIntent.getBroadcast(
        context, LiveCardNotifier.stableNotificationId("act:${card.id}:$action"), intent, PendingIntent.FLAG_UPDATE_CURRENT or mutability,
      )
    }

    /** Sent when the user swipes the card away (MC-306): its group's summary may have to go. */
    internal fun dismissIntent(context: Context, card: LiveCard): PendingIntent {
      val intent = Intent(context, LiveProgressActionReceiver::class.java).apply {
        setPackage(context.packageName)
        putExtra(EXTRA_CARD, card.id)
        putExtra(EXTRA_TAG, card.tag)
        putExtra(EXTRA_ACTION, DISMISSED)
      }
      val flags = PendingIntent.FLAG_UPDATE_CURRENT or
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) PendingIntent.FLAG_IMMUTABLE else 0
      return PendingIntent.getBroadcast(context, LiveCardNotifier.stableNotificationId("dismiss:${card.id}"), intent, flags)
    }

    /**
     * MC-569: has the board drop the tasks whose own time runs out (a card each would time out by itself). Inexact, so it needs
     * no permission; null takes the wake-up away.
     */
    internal fun schedulePrune(context: Context, at: Long?) {
      val alarms = context.getSystemService(Context.ALARM_SERVICE) as? AlarmManager ?: return
      val intent = Intent(context, LiveProgressActionReceiver::class.java).apply {
        setPackage(context.packageName)
        putExtra(EXTRA_CARD, PRUNE)
        putExtra(EXTRA_ACTION, PRUNE)
      }
      val flags = PendingIntent.FLAG_UPDATE_CURRENT or
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) PendingIntent.FLAG_IMMUTABLE else 0
      val pending = PendingIntent.getBroadcast(context, LiveCardNotifier.stableNotificationId(PRUNE), intent, flags)
      if (at == null) alarms.cancel(pending) else alarms.set(AlarmManager.RTC, at, pending)
    }

    private const val DISMISSED = "dismissed"
    private const val PRUNE = "prune"
  }

  override fun onReceive(context: Context, intent: Intent) {
    val app = context.applicationContext
    val id = intent.getStringExtra(EXTRA_CARD)?.takeIf(String::isNotBlank) ?: return
    val tag = intent.getStringExtra(EXTRA_TAG)?.takeIf(String::isNotBlank) ?: "mighty-live"
    val action = intent.getStringExtra(EXTRA_ACTION) ?: return
    when (action) {
      "stop" -> {
        val until = System.currentTimeMillis() + CONFIRM_MS
        if (LiveCardNotifier.redraw(app, id, tag, CardOverride(CardOverride.CONFIRM, until = until))) {
          // Best effort while the process lives; a 멈추기 after the time is up is refused below anyway.
          Handler(Looper.getMainLooper()).postDelayed({ LiveCardNotifier.endConfirm(app, id, tag) }, CONFIRM_MS + 300L)
        }
      }
      "stopCancel" -> LiveCardNotifier.redraw(app, id, tag, null)
      "stopConfirm" -> {
        val (card, override) = LiveCardNotifier.shown(app, id, tag) ?: return
        if (override?.mode != CardOverride.CONFIRM || System.currentTimeMillis() > override.until) {
          LiveCardNotifier.post(app, card, null)
          return
        }
        startTask(app, intent, card)
      }
      PRUNE -> LiveCardNotifier.prune(app)
      DISMISSED -> LiveCardNotifier.dismissed(app, id, tag)
      LiveCard.ANSWER_TEXT -> {
        val (card, override) = LiveCardNotifier.shown(app, id, tag) ?: return
        val typed = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(EXTRA_TEXT)?.toString()?.trim().orEmpty()
        // Posted again either way: the shade shows the field as sending until the card changes.
        if (typed.isEmpty()) LiveCardNotifier.post(app, card, override)
        else startTask(app, Intent(intent).putExtra(EXTRA_TEXT, typed), card)
      }
      "allow", "deny", "once", "always", "retry", "option0", "option1", "option2" -> {
        val (card, _) = LiveCardNotifier.shown(app, id, tag) ?: return
        startTask(app, intent, card)
      }
    }
  }

  /** Shows that the request is on its way, then hands it to the headless JS task. */
  private fun startTask(context: Context, intent: Intent, card: LiveCard) {
    LiveCardNotifier.post(context, card, CardOverride(CardOverride.BUSY))
    val service = Intent(context, LiveProgressActionService::class.java).apply {
      intent.extras?.let { putExtras(it) }
    }
    try {
      if (context.startService(service) != null) {
        HeadlessJsTaskService.acquireWakeLockNow(context)
        // The task always says what happened; if it never does (React did not start), the card does not stay on "보내는 중".
        Handler(Looper.getMainLooper()).postDelayed({ endBusy(context, card.id, card.tag) }, BUSY_MS)
        return
      }
    } catch (_: IllegalStateException) {
      // Not allowed to start from the background right now: the card says so below.
    } catch (_: SecurityException) {
    }
    LiveCardNotifier.post(context, card, CardOverride(CardOverride.OUTCOME, text = card.texts.failed))
  }

  private fun endBusy(context: Context, id: String, tag: String) {
    val (card, override) = LiveCardNotifier.shown(context, id, tag) ?: return
    if (override?.mode == CardOverride.BUSY) {
      LiveCardNotifier.post(context, card, CardOverride(CardOverride.OUTCOME, text = card.texts.failed))
    }
  }
}
