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
import java.io.File

/** The home-screen surface for an already authorized summary. It never contacts a host or answers a request. */
class MightyHomeWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    redraw(context, manager)
  }

  override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) {
    redraw(context, manager)
  }

  override fun onDisabled(context: Context) {
    schedule(context, null)
  }

  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == REEVALUATE) redraw(context, AppWidgetManager.getInstance(context))
    else super.onReceive(context, intent)
  }

  companion object {
    private const val REEVALUATE = "dev.mightycode.liveprogress.GLANCE_AGE"

    private fun cache(context: Context) =
      AtomicFile(File(context.noBackupFilesDir, "mighty-glance-v1.json"))

    @Synchronized
    fun setSnapshot(context: Context, json: String?): Boolean {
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
    private fun redraw(context: Context, manager: AppWidgetManager) {
      val file = cache(context)
      val snapshot = try {
        if (file.baseFile.length() in 1..HomeSnapshot.MAX_BYTES.toLong()) {
          HomeSnapshot.decode(String(file.readFully(), Charsets.UTF_8))
        } else null
      } catch (_: Exception) {
        null
      }
      update(context, manager, snapshot)
    }

    private fun update(context: Context, manager: AppWidgetManager, snapshot: HomeSnapshot?): Boolean {
      val ids = manager.getAppWidgetIds(ComponentName(context, MightyHomeWidget::class.java))
      if (ids.isEmpty()) return true
      val now = System.currentTimeMillis()
      val widget = HomeWidgetViews(context, snapshot, now)
      val scale = context.resources.configuration.fontScale
      var success = true
      for (id in ids) {
        try {
          val views = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // The launcher can swap layouts even when the application isn't running. Keep the
            // matrix below Android's maximum of 16 and preserve both widths in each height tier.
            RemoteViews(buildMap {
              for (height in listOf(100, 110, 128, 250, 288, 316)) {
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
      schedule(context, snapshot?.nextChange(now))
      return success
    }

    /** Only age existing data. This is an inexact, non-waking alarm, never a polling loop. */
    private fun schedule(context: Context, at: Long?) {
      val alarm = context.getSystemService(AlarmManager::class.java) ?: return
      val intent = Intent(context, MightyHomeWidget::class.java).setAction(REEVALUATE)
      val pending = PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
      if (at == null) alarm.cancel(pending)
      else alarm.set(AlarmManager.RTC, at, pending)
    }
  }
}
