package dev.printpilot.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder

private const val LIVE = "live"
private const val ALERTS = "alerts"
private const val LIVE_ID = 1

/**
 * Держит приложение живым, пока что-то печатается: без видимой службы Android
 * остановил бы его вместе с потоком данных. Данные приходят из Rust.
 */
class PrintService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val notice = current
    if (notice == null) {
      stopSelf()
      return START_NOT_STICKY
    }
    startForeground(LIVE_ID, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    running = true
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    running = false
    super.onDestroy()
  }

  companion object {
    @Volatile private var current: Notification? = null
    @Volatile private var running = false

    fun show(context: Context, args: NoticeArgs) {
      val manager = channel(context, LIVE, args.channel, NotificationManager.IMPORTANCE_LOW)
      val notice = builder(context, LIVE, args)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setProgress(100, args.percent, false)
        .build()
      current = notice
      if (running) {
        manager.notify(LIVE_ID, notice)
        return
      }
      // Из фона службу запускать нельзя: тогда ошибка уходит в журнал, а
      // уведомление появится при следующем открытии приложения.
      context.startForegroundService(Intent(context, PrintService::class.java))
    }

    fun hide(context: Context) {
      if (current == null) return
      current = null
      if (running) context.stopService(Intent(context, PrintService::class.java))
    }

    fun alert(context: Context, args: NoticeArgs) {
      val manager = channel(context, ALERTS, args.channel, NotificationManager.IMPORTANCE_HIGH)
      manager.notify(args.id, 0, builder(context, ALERTS, args).setAutoCancel(true).build())
    }

    private fun channel(context: Context, id: String, name: String, importance: Int): NotificationManager {
      val manager = context.getSystemService(NotificationManager::class.java)
      manager.createNotificationChannel(NotificationChannel(id, name.ifEmpty { id }, importance))
      return manager
    }

    private fun builder(context: Context, channel: String, args: NoticeArgs): Notification.Builder {
      val open = PendingIntent.getActivity(
        context,
        0,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE,
      )
      return Notification.Builder(context, channel)
        .setSmallIcon(R.drawable.ic_print)
        .setContentTitle(args.title)
        .setContentText(args.text)
        .setContentIntent(open)
    }
  }
}
