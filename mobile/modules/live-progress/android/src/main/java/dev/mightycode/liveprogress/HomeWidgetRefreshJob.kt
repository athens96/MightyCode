package dev.mightycode.liveprogress

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.os.Bundle
import com.facebook.react.ReactApplication
import com.facebook.react.ReactHost
import com.facebook.react.ReactInstanceEventListener
import com.facebook.react.bridge.Arguments
import com.facebook.react.bridge.ReactContext
import com.facebook.react.bridge.UiThreadUtil
import com.facebook.react.jstasks.HeadlessJsTaskConfig
import com.facebook.react.jstasks.HeadlessJsTaskContext
import com.facebook.react.jstasks.HeadlessJsTaskEventListener

/**
 * MC-567: refreshes a placed widget about every half hour, so it does not wait for a push or the button. The system picks the
 * moment (never without a network or on a low battery, later while the phone dozes). It runs the button's JS task inside the
 * job: a job may not start [HomeWidgetRefreshService] from the background.
 */
class HomeWidgetRefreshJob : JobService(), HeadlessJsTaskEventListener {
  private var params: JobParameters? = null
  private var tasks: HeadlessJsTaskContext? = null
  private var taskId: Int? = null
  private var waiting: Pair<ReactHost, ReactInstanceEventListener>? = null

  override fun onStartJob(params: JobParameters): Boolean {
    if (!MightyHomeWidget.wantsRefresh(this, System.currentTimeMillis())) return false
    val host = (application as? ReactApplication)?.reactHost ?: return false
    this.params = params
    val context = host.currentReactContext
    if (context != null) {
      start(context)
      return true
    }
    val listener = object : ReactInstanceEventListener {
      override fun onReactContextInitialized(context: ReactContext) {
        host.removeReactInstanceEventListener(this)
        waiting = null
        start(context)
      }
    }
    waiting = host to listener
    host.addReactInstanceEventListener(listener)
    host.start()
    return true
  }

  private fun start(context: ReactContext) {
    UiThreadUtil.runOnUiThread {
      // The system may have stopped the job while React started.
      if (params == null) return@runOnUiThread
      val running = HeadlessJsTaskContext.getInstance(context)
      tasks = running
      running.addTaskEventListener(this)
      // Allowed in the foreground too: the app may be opened while it runs.
      taskId = running.startTask(
        HeadlessJsTaskConfig(HomeWidgetRefreshService.TASK_KEY, Arguments.fromBundle(Bundle()), HomeWidgetRefreshService.TIMEOUT_MS, true),
      )
    }
  }

  override fun onHeadlessJsTaskStart(taskId: Int) = Unit

  override fun onHeadlessJsTaskFinish(taskId: Int) {
    UiThreadUtil.runOnUiThread {
      if (taskId != this.taskId) return@runOnUiThread
      val done = params
      release()
      if (done != null) jobFinished(done, false)
    }
  }

  /** The system took the job back. The next period tries again. */
  override fun onStopJob(params: JobParameters): Boolean {
    release()
    return false
  }

  private fun release() {
    waiting?.let { (host, listener) -> host.removeReactInstanceEventListener(listener) }
    waiting = null
    tasks?.removeTaskEventListener(this)
    tasks = null
    taskId = null
    params = null
  }

  companion object {
    const val ID = 475_567
    const val PERIOD_MS = 30 * 60_000L

    /** Keeps one job while a widget is placed. Scheduling it again would restart its period. */
    fun ensure(context: Context) {
      val scheduler = context.getSystemService(JobScheduler::class.java) ?: return
      try {
        if (scheduler.getPendingJob(ID) != null) return
        scheduler.schedule(
          JobInfo.Builder(ID, ComponentName(context, HomeWidgetRefreshJob::class.java))
            .setPeriodic(PERIOD_MS)
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
            .setRequiresBatteryNotLow(true)
            .build(),
        )
      } catch (_: RuntimeException) {
        // The widget still follows pushes, the open app and its button.
      }
    }

    fun cancel(context: Context) {
      context.getSystemService(JobScheduler::class.java)?.cancel(ID)
    }
  }
}
