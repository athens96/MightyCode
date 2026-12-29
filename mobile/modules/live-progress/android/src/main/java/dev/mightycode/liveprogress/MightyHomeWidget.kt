package dev.mightycode.liveprogress

import android.app.AlarmManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.AtomicFile
import android.util.SizeF
import android.widget.RemoteViews
import com.facebook.react.HeadlessJsTaskService
import java.io.File

/**
 * The home-screen surface for an already authorized summary. It never contacts a host or answers a request itself; its
 * refresh button (MC-475) starts the app's headless task, which writes a new snapshot through [setSnapshot], and
 * so does [HomeWidgetRefreshJob] now and then (MC-567).
 */
class MightyHomeWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    redraw(context, manager)
  }

  override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) {
    redraw(context, manager)
  }

  override fun onDisabled(context: Context) {
    schedule(context, null)
    HomeWidgetRefreshJob.cancel(context)
  }

  override fun onReceive(context: Context, intent: Intent) {
    when (intent.action) {
      REEVALUATE -> redraw(context, AppWidgetManager.getInstance(context))
      REFRESH -> refresh(context)
      else -> super.onReceive(context, intent)
    }
  }

  companion object {
    private const val REEVALUATE = "dev.mightycode.liveprogress.GLANCE_AGE"
    /** MC-475: the header's refresh button. Only the widget's own PendingIntent sends it (the receiver is not exported). */
    const val REFRESH = "dev.mightycode.liveprogress.GLANCE_REFRESH"
    const val REFRESH_REQUEST = 1
    /** How long the pill says "Updating…" at most; the task itself stops after [HomeWidgetRefreshService]'s 40 s. */
    const val REFRESH_MS = 45_000L
    /** A widget drawn this recently needs no refresh of its own (MC-567). */
    private const val REFRESH_AFTER_MS = 10 * 60_000L
    private const val PREFS = "mighty-glance"
    private const val LAYOUT = "layout"
    private const val REFRESHING = "refreshingUntil"

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The layout the user picked: `limits` (the default), `rings` or `tasks`. */
    fun layout(context: Context): String =
      prefs(context).getString(LAYOUT, null)?.takeIf { it in HomeWidgetViews.STYLES } ?: HomeWidgetViews.LIMITS

    /** Saves the layout and redraws every widget. An unknown name changes nothing. */
    fun setLayout(context: Context, value: String): Boolean {
      if (value !in HomeWidgetViews.STYLES) return false
      prefs(context).edit().putString(LAYOUT, value).apply()
      redraw(context, AppWidgetManager.getInstance(context))
      return true
    }

    private fun refreshingUntil(context: Context) = prefs(context).getLong(REFRESHING, 0L)

    /**
     * The refresh button: say "Updating…", then run the app's headless task, which reads the computers again and calls
     * [setSnapshot] (or [endRefresh] when nothing changed). A second tap while it runs does nothing.
     */
    @Synchronized
    fun refresh(context: Context) {
      val now = System.currentTimeMillis()
      if (refreshingUntil(context) > now) return
      prefs(context).edit().putLong(REFRESHING, now + REFRESH_MS).apply()
      val manager = AppWidgetManager.getInstance(context)
      redraw(context, manager)
      try {
        if (context.startService(Intent(context, HomeWidgetRefreshService::class.java)) != null) {
          HeadlessJsTaskService.acquireWakeLockNow(context)
          return
        }
      } catch (_: IllegalStateException) {
        // Not allowed to start from the background right now: the pill goes back to the last update time.
      } catch (_: SecurityException) {
      }
      endRefresh(context)
    }

    /** The refresh is over, with or without a new snapshot. */
    @Synchronized
    fun endRefresh(context: Context) {
      prefs(context).edit().remove(REFRESHING).apply()
      redraw(context, AppWidgetManager.getInstance(context))
    }

    private fun cache(context: Context) =
      AtomicFile(File(context.noBackupFilesDir, "mighty-glance-v1.json"))

    @Synchronized
    fun setSnapshot(context: Context, json: String?): Boolean {
      prefs(context).edit().remove(REFRESHING).apply()
      val snapshot = json?.let(HomeSnapshot::decode)
      val file = cache(context)
      val saved = try {
        if (snapshot == null) {
          file.delete()
        } else {
          val bytes = snapshot.encode().toByteArray()
          val stream = file.startWrite()
          try {
            stream.write(bytes)
            file.finishWrite(stream)
          } catch (e: Exception) {
            file.failWrite(stream)
            throw e
          }
        }
        json == null || snapshot != null
      } catch (_: Exception) {
        // Never paint the previously visible names after a failed privacy change.
        file.delete()
        false
      }
      return update(context, AppWidgetManager.getInstance(context), if (saved) snapshot else null) && saved
    }

    @Synchronized
    private fun load(context: Context): HomeSnapshot? {
      val file = cache(context)
      return try {
        if (file.baseFile.length() in 1..HomeSnapshot.MAX_BYTES.toLong()) {
          HomeSnapshot.decode(String(file.readFully(), Charsets.UTF_8))
        } else null
      } catch (_: Exception) {
        null
      }
    }

    @Synchronized
    private fun redraw(context: Context, manager: AppWidgetManager) {
      update(context, manager, load(context))
    }

    private fun widgets(context: Context, manager: AppWidgetManager) =
      manager.getAppWidgetIds(ComponentName(context, MightyHomeWidget::class.java))

    /** MC-567: whether a refresh nobody asked for is worth it: a widget is placed, and no push or open app drew it lately. */
    fun wantsRefresh(context: Context, now: Long): Boolean {
      if (widgets(context, AppWidgetManager.getInstance(context)).isEmpty()) return false
      val age = now - (load(context)?.updatedAt ?: 0L)
      return age !in -60_000L until REFRESH_AFTER_MS
    }

    private fun update(context: Context, manager: AppWidgetManager, snapshot: HomeSnapshot?): Boolean {
      val ids = widgets(context, manager)
      if (ids.isEmpty()) return true
      HomeWidgetRefreshJob.ensure(context)
      val now = System.currentTimeMillis()
      val until = refreshingUntil(context).takeIf { it > now }
      val widget = HomeWidgetViews(context, snapshot, now, layout(context), until != null)
      val scale = context.resources.configuration.fontScale
      var success = true
      for (id in ids) {
        try {
          val views = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // The launcher can swap layouts even when the application isn't running. Keep the
            // matrix within Android's maximum of 16 and preserve both widths in each height tier.
            RemoteViews(buildMap {
              for (height in listOf(100, 110, 128, 160, 200, 250, 288, 316)) {
                for (width in listOf(200, HomeWidgetViews.WIDE)) {
                  put(SizeF(width.toFloat(), height.toFloat()), widget.render(height, scale, width))
                }
              }
            })
          } else {
            val options = manager.getAppWidgetOptions(id)
            val landscape = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 128)
            val portrait = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 128)
            val wide = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, 230)
            val narrow = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 230)
            RemoteViews(widget.render(landscape, scale, wide), widget.render(portrait, scale, narrow))
          }
          manager.updateAppWidget(id, views)
        } catch (_: RuntimeException) {
          // A removed widget or a launcher with tighter limits must not prevent other copies from updating.
          success = false
          runCatching { manager.updateAppWidget(id, HomeWidgetViews(context, null, now).render(128, scale)) }
        }
      }
      // The ages and resets move on, a low limit counts down, and "Updating…" ends even when the task never answers.
      schedule(context, listOfNotNull(snapshot?.nextChange(now), HomeWidgetViews.nextTick(snapshot, now), until).minOrNull())
      return success
    }

    /** Only age existing data or end a refresh. This is an inexact, non-waking alarm, never a polling loop. */
    private fun schedule(context: Context, at: Long?) {
      val alarm = context.getSystemService(AlarmManager::class.java) ?: return
      val intent = Intent(context, MightyHomeWidget::class.java).setAction(REEVALUATE)
      val pending = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
      if (at == null) alarm.cancel(pending)
      else alarm.set(AlarmManager.RTC, at, pending)
    }
  }
}
