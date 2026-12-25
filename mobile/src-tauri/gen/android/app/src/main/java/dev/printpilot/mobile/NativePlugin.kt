package dev.printpilot.mobile

import android.Manifest
import android.app.Activity
import android.app.ActivityManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.BatteryManager
import android.os.Build
import android.os.Debug
import android.os.PowerManager
import android.os.Process
import android.os.SystemClock
import android.provider.MediaStore
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.view.HapticFeedbackConstants
import android.view.WindowManager
import androidx.core.view.WindowCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class TextArgs {
  lateinit var text: String
}

@InvokeArg
class FlagArgs {
  var on: Boolean = false
}

@InvokeArg
class SaveArgs {
  lateinit var path: String
  lateinit var name: String
}

@InvokeArg
class NoticeArgs {
  var channel: String = ""
  var id: String = ""
  var title: String = ""
  var text: String = ""
  var percent: Int = 0
}

private const val KEY_ALIAS = "printpilot-token"
private const val STORE = "AndroidKeyStore"
private const val IV_BYTES = 12

/** То, чего нет в WebView: хранилище ключей, вибрация, экран без гашения. */
@TauriPlugin
class NativePlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun seal(invoke: Invoke) = answer(invoke) {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, key())
    val sealed = cipher.iv + cipher.doFinal(it.toByteArray())
    Base64.encodeToString(sealed, Base64.NO_WRAP)
  }

  @Command
  fun unseal(invoke: Invoke) = answer(invoke) {
    val sealed = Base64.decode(it, Base64.NO_WRAP)
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 0, IV_BYTES))
    String(cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES))
  }

  /** Системный отклик: уважает настройки вибрации телефона. */
  @Command
  fun haptic(invoke: Invoke) {
    val effect = when (invoke.parseArgs(TextArgs::class.java).text) {
      "confirm" -> HapticFeedbackConstants.CONFIRM
      "reject" -> HapticFeedbackConstants.REJECT
      "hold" -> HapticFeedbackConstants.LONG_PRESS
      else -> HapticFeedbackConstants.CLOCK_TICK
    }
    activity.runOnUiThread { activity.window.decorView.performHapticFeedback(effect) }
    invoke.resolve()
  }

  @Command
  fun keepAwake(invoke: Invoke) {
    val on = invoke.parseArgs(FlagArgs::class.java).on
    activity.runOnUiThread {
      val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
      if (on) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
    }
    invoke.resolve()
  }

  /** Кладёт скачанный файл в «Загрузки»; разрешение для этого не нужно. */
  @Command
  fun save(invoke: Invoke) = attempt(invoke) {
    val args = invoke.parseArgs(SaveArgs::class.java)
    val resolver = activity.contentResolver
    val target = resolver.insert(
      MediaStore.Downloads.EXTERNAL_CONTENT_URI,
      ContentValues().apply {
        put(MediaStore.Downloads.DISPLAY_NAME, args.name)
        put(MediaStore.Downloads.MIME_TYPE, "application/octet-stream")
      },
    ) ?: error("downloads")
    try {
      resolver.openOutputStream(target)!!.use { out -> File(args.path).inputStream().use { it.copyTo(out) } }
    } catch (error: Exception) {
      resolver.delete(target, null, null)
      throw error
    }
  }

  @Command
  fun askNotifications(invoke: Invoke) {
    val permission = Manifest.permission.POST_NOTIFICATIONS
    if (Build.VERSION.SDK_INT >= 33 && activity.checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
      activity.runOnUiThread { activity.requestPermissions(arrayOf(permission), 47) }
    }
    invoke.resolve()
  }

  @Command
  fun live(invoke: Invoke) = attempt(invoke) { PrintService.show(activity, invoke.parseArgs(NoticeArgs::class.java)) }

  @Command
  fun quiet(invoke: Invoke) = attempt(invoke) { PrintService.hide(activity) }

  @Command
  fun alert(invoke: Invoke) = attempt(invoke) { PrintService.alert(activity, invoke.parseArgs(NoticeArgs::class.java)) }

  /**
   * Счётчики для показа нагрузки. Процессор — только этого процесса: страницу
   * рисует отдельный процесс WebView, и его время Android не выдаёт.
   */
  @Command
  fun load(invoke: Invoke) = answer(invoke) {
    val battery = activity.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
    fun reading(name: String) = battery?.getIntExtra(name, Int.MIN_VALUE)?.takeIf { it != Int.MIN_VALUE }
    val current = activity.getSystemService(BatteryManager::class.java)
      .getIntProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW).takeIf { it != Int.MIN_VALUE && it != 0 }
    val memory = ActivityManager.MemoryInfo()
    (activity.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).getMemoryInfo(memory)
    JSObject()
      .put("cpu_ms", Process.getElapsedCpuTime())
      .put("at_ms", SystemClock.elapsedRealtime())
      .put("cores", Runtime.getRuntime().availableProcessors())
      .put("app_memory", Debug.getPss() * 1024)
      .put("system_memory", memory.totalMem - memory.availMem)
      .put("total_memory", memory.totalMem)
      .put("temperature_tenths", reading(BatteryManager.EXTRA_TEMPERATURE))
      .put("voltage_mv", reading(BatteryManager.EXTRA_VOLTAGE))
      .put("current", current)
      .put("plugged", (reading(BatteryManager.EXTRA_PLUGGED) ?: 0) != 0)
      .put("thermal", activity.getSystemService(PowerManager::class.java).currentThermalStatus)
      .toString()
  }

  /** Отступы от вырезов, системных полос и клавиатуры, в точках CSS. */
  @Command
  fun insets(invoke: Invoke) {
    activity.runOnUiThread { invoke.resolve(JSObject().put("text", (activity as MainActivity).insets())) }
  }

  /** Тёмные значки системных полос на светлой теме и наоборот. */
  @Command
  fun paintBars(invoke: Invoke) {
    val light = invoke.parseArgs(FlagArgs::class.java).on
    activity.runOnUiThread {
      WindowCompat.getInsetsController(activity.window, activity.window.decorView).apply {
        isAppearanceLightStatusBars = light
        isAppearanceLightNavigationBars = light
      }
    }
    invoke.resolve()
  }

  /** «Назад» на главном экране: свернуть, а не закрыть — печать остаётся под присмотром. */
  @Command
  fun toBackground(invoke: Invoke) {
    activity.runOnUiThread { activity.moveTaskToBack(true) }
    invoke.resolve()
  }

  private fun attempt(invoke: Invoke, work: () -> Unit) {
    try {
      work()
      invoke.resolve()
    } catch (error: Exception) {
      invoke.reject(error.message ?: error.javaClass.simpleName)
    }
  }

  private fun answer(invoke: Invoke, work: (String) -> String) {
    try {
      val text = work(invoke.parseArgs(TextArgs::class.java).text)
      invoke.resolve(JSObject().put("text", text))
    } catch (error: Exception) {
      invoke.reject(error.message ?: "keystore")
    }
  }

  private fun key(): SecretKey {
    val store = KeyStore.getInstance(STORE).apply { load(null) }
    (store.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
    val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE)
    generator.init(
      KeyGenParameterSpec.Builder(
        KEY_ALIAS,
        KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
      )
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build(),
    )
    return generator.generateKey()
  }
}
