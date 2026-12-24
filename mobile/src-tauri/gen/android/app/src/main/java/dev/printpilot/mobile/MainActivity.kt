package dev.printpilot.mobile

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var bars = Insets.NONE
  private var keyboard = 0

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  /**
   * Старые версии WebView не сообщают странице о системных полосах и
   * клавиатуре, новые сообщают по-разному. Поэтому отступы передаём сами, а
   * от WebView их скрываем.
   */
  override fun onWebViewCreate(webView: WebView) {
    ViewCompat.setOnApplyWindowInsetsListener(webView) { _, insets ->
      bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      keyboard = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      webView.evaluateJavascript("window.ppInsets?.('${insets()}')", null)
      WindowInsetsCompat.CONSUMED
    }
  }

  /** Сверху, справа, снизу, слева, клавиатура. */
  fun insets(): String {
    val density = resources.displayMetrics.density
    return listOf(bars.top, bars.right, bars.bottom, bars.left, keyboard).joinToString(",") { (it / density).toString() }
  }
}
