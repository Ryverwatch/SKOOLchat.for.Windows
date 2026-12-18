package com.skoolchat.app

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.webkit.CookieManager
import android.webkit.PermissionRequest
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import java.net.HttpURLConnection
import java.net.URL

class MainActivity : Activity() {

    private lateinit var web: WebView
    private var pendingPermission: PermissionRequest? = null

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        web = WebView(this)
        setContentView(web)

        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        web.settings.mediaPlaybackRequiresUserGesture = false
        CookieManager.getInstance().setAcceptCookie(true)

        web.webViewClient = object : WebViewClient() {
            // Pages on the site stay in the app; everything else opens in the default browser.
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val uri = request.url
                val host = uri.host?.lowercase()
                val isWeb = uri.scheme == "http" || uri.scheme == "https"
                val internal = isWeb && host != null &&
                    (host == "figma.site" || host.endsWith(".figma.site") ||
                        host == "figma.com" || host.endsWith(".figma.com"))
                if (internal) return false
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, uri))
                } catch (e: Exception) {
                    // No app can open this link; ignore it.
                }
                return true
            }

            override fun onReceivedError(
                view: WebView,
                request: WebResourceRequest,
                error: WebResourceError
            ) {
                if (request.isForMainFrame) {
                    view.loadDataWithBaseURL(null, OFFLINE_HTML, "text/html", "UTF-8", null)
                }
            }
        }

        // Let the site use the microphone (asks the user for Android permission first).
        web.webChromeClient = object : WebChromeClient() {
            override fun onPermissionRequest(request: PermissionRequest) {
                runOnUiThread {
                    if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
                        PackageManager.PERMISSION_GRANTED
                    ) {
                        request.grant(request.resources)
                    } else {
                        pendingPermission = request
                        requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
                    }
                }
            }
        }

        web.loadUrl(SITE_URL)
        checkForUpdate()
    }

    // Ask GitHub which version is newest. If it's newer than this one, offer to download it.
    private fun checkForUpdate() {
        Thread {
            try {
                val conn = URL(VERSION_URL).openConnection() as HttpURLConnection
                conn.connectTimeout = 8000
                conn.readTimeout = 8000
                val remote = conn.inputStream.bufferedReader().use { it.readText() }
                    .trim().toIntOrNull()
                conn.disconnect()
                if (remote != null && remote > BuildConfig.VERSION_CODE) {
                    runOnUiThread { showUpdateDialog() }
                }
            } catch (e: Exception) {
                // No internet or no release yet; try again next time the app opens.
            }
        }.start()
    }

    // Shows every time the app opens, until the new version is installed.
    private fun showUpdateDialog() {
        if (isFinishing) return
        AlertDialog.Builder(this)
            .setTitle("New Version Available")
            .setMessage(
                "A new version of SKOOLchat is available. Download it from GitHub and install it. " +
                    "This message will keep showing each time you open the app until you update."
            )
            .setPositiveButton("Open GitHub") { _, _ ->
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(GITHUB_URL)))
                } catch (e: Exception) {
                    // No app can open the link.
                }
            }
            .setNegativeButton("Close", null)
            .show()
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        val request = pendingPermission
        pendingPermission = null
        if (request != null) {
            if (grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED) {
                request.grant(request.resources)
            } else {
                request.deny()
            }
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (web.canGoBack()) web.goBack() else super.onBackPressed()
    }

    companion object {
        const val SITE_URL = "https://jynx.figma.site"
        const val UPDATE_BASE = "https://github.com/Ryverwatch/SKOOLchat.for.Android/releases/download/latest"
        const val VERSION_URL = "$UPDATE_BASE/version.txt"
        const val GITHUB_URL = "https://github.com/Ryverwatch/SKOOLchat.for.Android/releases/latest"

        const val OFFLINE_HTML = """
<!doctype html>
<html><head><meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  body { margin:0; height:100vh; display:flex; align-items:center; justify-content:center;
         font-family: sans-serif; background:#f5f5f7; color:#222; text-align:center; }
  .card { padding:24px; max-width:360px; }
  button { margin-top:16px; padding:10px 24px; font-size:16px; border:0; border-radius:8px;
           background:#4f46e5; color:#fff; }
</style></head>
<body><div class="card">
  <h2>Can't connect</h2>
  <p>SKOOLchat couldn't reach the website. Check your internet connection and try again.</p>
  <button onclick="window.location='https://jynx.figma.site'">Try again</button>
</div></body></html>
"""
    }
}
