package com.johnny.holmes

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/**
 * Talks to Supabase for the widgets. The widgets sign in on their own (once, when you log in
 * in the app), so their token refreshes never get in the way of the page's own session.
 */
object Sync {
    private class Reply(val code: Int, val body: String)

    private fun http(method: String, url: String, headers: Map<String, String>, body: String? = null): Reply {
        val conn = URL(url).openConnection() as HttpURLConnection
        return try {
            conn.requestMethod = method
            conn.connectTimeout = 10_000
            conn.readTimeout = 15_000
            for ((k, v) in headers) conn.setRequestProperty(k, v)
            if (body != null) {
                conn.doOutput = true
                conn.setRequestProperty("Content-Type", "application/json")
                conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
            }
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            Reply(code, stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: "")
        } finally {
            conn.disconnect()
        }
    }

    /** Signs the widgets in with the same email and password you used in the app. */
    fun signIn(ctx: Context, url: String, key: String, email: String, password: String): Boolean {
        Store.saveProject(ctx, url, key)
        val body = JSONObject().put("email", email).put("password", password).toString()
        val r = runCatching { http("POST", "${url.trimEnd('/')}/auth/v1/token?grant_type=password", mapOf("apikey" to key), body) }.getOrNull()
            ?: return false
        return saveTokenReply(ctx, r)
    }

    private fun saveTokenReply(ctx: Context, r: Reply): Boolean {
        if (r.code !in 200..299) return false
        val j = runCatching { JSONObject(r.body) }.getOrNull() ?: return false
        val access = j.optString("access_token")
        val refresh = j.optString("refresh_token")
        if (access.isEmpty() || refresh.isEmpty()) return false
        Store.saveTokens(ctx, access, refresh, j.optLong("expires_in", 3600))
        return true
    }

    /** A valid access token, refreshing it when it has (nearly) expired. */
    @Synchronized
    private fun token(ctx: Context): String? {
        val access = Store.accessToken(ctx)
        if (access != null && Store.accessExpires(ctx) - 60_000 > System.currentTimeMillis()) return access
        val url = Store.url(ctx) ?: return null
        val key = Store.key(ctx) ?: return null
        val refresh = Store.refreshToken(ctx) ?: return null
        val body = JSONObject().put("refresh_token", refresh).toString()
        val r = runCatching { http("POST", "$url/auth/v1/token?grant_type=refresh_token", mapOf("apikey" to key), body) }.getOrNull()
            ?: return null // offline: try again next time
        if (saveTokenReply(ctx, r)) return Store.accessToken(ctx)
        if (r.code in 400..499) Store.clearSession(ctx) // the login was revoked: sign in again in the app
        return null
    }

    private fun authHeaders(ctx: Context, token: String): Map<String, String> =
        mapOf("apikey" to (Store.key(ctx) ?: ""), "Authorization" to "Bearer $token")

    /** Downloads the latest snapshot the PC uploaded. */
    fun refreshSnapshot(ctx: Context): Boolean {
        val token = token(ctx) ?: return false
        val url = Store.url(ctx) ?: return false
        val r = runCatching { http("GET", "$url/rest/v1/nora_snapshot?select=data", authHeaders(ctx, token)) }.getOrNull() ?: return false
        if (r.code !in 200..299) return false
        val rows = runCatching { JSONArray(r.body) }.getOrNull() ?: return false
        val data = rows.optJSONObject(0)?.optJSONObject("data") ?: return false
        Store.saveSnapshot(ctx, data.toString())
        return true
    }

    /** Asks the PC to tick (or untick) a to-do, the same way the phone page does. */
    fun sendTodoDone(ctx: Context, id: Long, done: Boolean): Boolean {
        val token = token(ctx) ?: return false
        val url = Store.url(ctx) ?: return false
        val body = JSONObject()
            .put("kind", "set_todo_done")
            .put("payload", JSONObject().put("id", id).put("done", done))
            .toString()
        val headers = authHeaders(ctx, token) + ("Prefer" to "return=minimal")
        val r = runCatching { http("POST", "$url/rest/v1/nora_inbox", headers, body) }.getOrNull() ?: return false
        return r.code in 200..299
    }

    /** Puts several requests in the inbox in one go (Samsung Health sync). */
    fun sendInbox(ctx: Context, items: List<Pair<String, JSONObject>>): Boolean {
        val token = token(ctx) ?: return false
        val url = Store.url(ctx) ?: return false
        for (chunk in items.chunked(200)) {
            val body = JSONArray()
            for ((kind, payload) in chunk) body.put(JSONObject().put("kind", kind).put("payload", payload))
            val headers = authHeaders(ctx, token) + ("Prefer" to "return=minimal")
            val r = runCatching { http("POST", "$url/rest/v1/nora_inbox", headers, body.toString()) }.getOrNull() ?: return false
            if (r.code !in 200..299) return false
        }
        return true
    }

    /** Sets today's count of a habit on the PC, like the phone page. */
    fun sendHabitCount(ctx: Context, id: Long, day: String, count: Int): Boolean {
        val token = token(ctx) ?: return false
        val url = Store.url(ctx) ?: return false
        val body = JSONObject()
            .put("kind", "habit_count")
            .put("payload", JSONObject().put("id", id).put("day", day).put("count", count))
            .toString()
        val headers = authHeaders(ctx, token) + ("Prefer" to "return=minimal")
        val r = runCatching { http("POST", "$url/rest/v1/nora_inbox", headers, body) }.getOrNull() ?: return false
        return r.code in 200..299
    }

    /** Redraws every Holmes widget on the home screen from what is stored. */
    fun redrawAll(ctx: Context) {
        val mgr = AppWidgetManager.getInstance(ctx)
        val cal = mgr.getAppWidgetIds(ComponentName(ctx, CalendarWidget::class.java))
        for (id in cal) CalendarWidget.render(ctx, mgr, id)
        val todo = mgr.getAppWidgetIds(ComponentName(ctx, TodoWidget::class.java))
        for (id in todo) TodoWidget.render(ctx, mgr, id)
        if (todo.isNotEmpty()) mgr.notifyAppWidgetViewDataChanged(todo, R.id.list)
        val habits = mgr.getAppWidgetIds(ComponentName(ctx, HabitWidget::class.java))
        for (id in habits) HabitWidget.render(ctx, mgr, id)
        if (habits.isNotEmpty()) mgr.notifyAppWidgetViewDataChanged(habits, R.id.list)
        for (id in mgr.getAppWidgetIds(ComponentName(ctx, FirstsWidget::class.java))) FirstsWidget.render(ctx, mgr, id)
    }
}
