package com.johnny.holmes

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.app.AlertDialog
import android.webkit.JsResult
import android.webkit.WebChromeClient
import android.webkit.JavascriptInterface
import android.webkit.WebSettings
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout

/**
 * The Holmes phone page (GitHub Pages) in a full-screen WebView. The page tells the app
 * when you log in or out and hands over each snapshot it loads, so the widgets stay current.
 */
class MainActivity : Activity() {
    private lateinit var web: WebView
    private lateinit var frame: FrameLayout

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        web = WebView(this)
        web.setBackgroundColor(getColor(R.color.page_bg))
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        // Online: always fetch the page fresh, so a page update shows on the next start.
        // Offline: fall back to the last copy.
        val cm = getSystemService(ConnectivityManager::class.java)
        val online = cm?.getNetworkCapabilities(cm.activeNetwork)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
        web.settings.cacheMode = if (online) WebSettings.LOAD_NO_CACHE else WebSettings.LOAD_CACHE_ELSE_NETWORK
        web.addJavascriptInterface(Bridge(), "HolmesAndroid")
        // Without this, the page's confirm() always answers "no" (so deleting did nothing).
        web.webChromeClient = object : WebChromeClient() {
            override fun onJsConfirm(view: WebView, url: String?, message: String?, result: JsResult): Boolean {
                AlertDialog.Builder(this@MainActivity)
                    .setMessage(message)
                    .setPositiveButton("확인") { _, _ -> result.confirm() }
                    .setNegativeButton("취소") { _, _ -> result.cancel() }
                    .setOnCancelListener { result.cancel() }
                    .show()
                return true
            }

            override fun onJsAlert(view: WebView, url: String?, message: String?, result: JsResult): Boolean {
                AlertDialog.Builder(this@MainActivity)
                    .setMessage(message)
                    .setPositiveButton("확인") { _, _ -> result.confirm() }
                    .setOnCancelListener { result.confirm() }
                    .show()
                return true
            }
        }
        web.webViewClient = object : WebViewClient() {
            // Links to other sites open in the browser.
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val url = request.url
                if (url.host == Uri.parse(PAGE).host) return false
                runCatching { startActivity(Intent(Intent.ACTION_VIEW, url)) }
                return true
            }
        }
        // Android 15 draws apps edge to edge: keep the page clear of the status and navigation bars.
        // (Padding on the WebView itself doesn't move its content, so it goes on a frame around it.)
        frame = FrameLayout(this)
        frame.setBackgroundColor(getColor(R.color.page_bg))
        frame.addView(web, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        frame.setOnApplyWindowInsetsListener { v, insets ->
            // The frame takes the bars' space, so the page inside doesn't also make room for them.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
                v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
                WindowInsets.CONSUMED
            } else {
                @Suppress("DEPRECATION")
                v.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop, insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
                @Suppress("DEPRECATION")
                insets.consumeSystemWindowInsets()
            }
        }
        setContentView(frame)
        styleBars()
        if (savedInstanceState != null) web.restoreState(savedInstanceState) else web.loadUrl(PAGE + tabHash(intent))
        // Samsung Health: a sync now (if set up) and every few hours.
        HealthWorker.schedule(applicationContext)
    }

    private fun tabHash(intent: Intent?): String = intent?.getStringExtra(EXTRA_TAB)?.let { "#$it" } ?: ""

    /** Dark status-bar icons on the light page, light ones on the dark page. */
    private fun styleBars() {
        val night = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (night) 0 else light, light)
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = if (night) 0 else View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
        }
        @Suppress("DEPRECATION")
        window.statusBarColor = getColor(R.color.page_bg)
        @Suppress("DEPRECATION")
        window.navigationBarColor = getColor(R.color.page_bg)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        web.setBackgroundColor(getColor(R.color.page_bg))
        frame.setBackgroundColor(getColor(R.color.page_bg))
        styleBars()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        val tab = intent.getStringExtra(EXTRA_TAB) ?: return
        web.evaluateJavascript("window.holmesGoTab && window.holmesGoTab('$tab')", null)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        web.saveState(outState)
    }

    @Deprecated("Back goes back in the page first")
    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        if (web.canGoBack()) {
            web.goBack()
        } else {
            super.onBackPressed()
        }
    }

    override fun onStop() {
        super.onStop()
        // Whatever the page last loaded is on the home screen when you leave the app.
        Sync.redrawAll(applicationContext)
    }

    /** Called from the page's JavaScript as window.HolmesAndroid. */
    private inner class Bridge {
        @JavascriptInterface
        fun signIn(url: String, key: String, email: String, password: String) {
            val ctx = applicationContext
            Thread {
                if (Sync.signIn(ctx, url, key, email, password)) Sync.refreshSnapshot(ctx)
                Sync.redrawAll(ctx)
            }.start()
        }

        @JavascriptInterface
        fun signOut() {
            Store.clearSession(applicationContext)
            Sync.redrawAll(applicationContext)
        }

        @JavascriptInterface
        fun openHealthSync() {
            startActivity(Intent(this@MainActivity, HealthSyncActivity::class.java))
        }

        @JavascriptInterface
        fun syncHealth() {
            HealthWorker.syncNow(applicationContext)
        }

        @JavascriptInterface
        fun hasSession(): Boolean = Store.hasSession(applicationContext)

        @JavascriptInterface
        fun setSnapshot(json: String) {
            Store.saveSnapshot(applicationContext, json)
            Sync.redrawAll(applicationContext)
        }
    }

    companion object {
        const val PAGE = "https://johnny63100.github.io/scheduler/"
        const val EXTRA_TAB = "tab"
    }
}
