package com.johnny.holmes

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONObject

/**
 * Everything the app keeps on the phone: the Supabase project, the widgets' own login
 * (a refresh token, never the password), the last snapshot the PC uploaded, and to-dos
 * ticked in the widget that the PC hasn't confirmed yet.
 */
object Store {
    private fun prefs(ctx: Context): SharedPreferences = ctx.getSharedPreferences("holmes", Context.MODE_PRIVATE)

    fun url(ctx: Context): String? = prefs(ctx).getString("url", null)
    fun key(ctx: Context): String? = prefs(ctx).getString("key", null)
    fun refreshToken(ctx: Context): String? = prefs(ctx).getString("refresh", null)
    fun accessToken(ctx: Context): String? = prefs(ctx).getString("access", null)
    fun accessExpires(ctx: Context): Long = prefs(ctx).getLong("access_exp", 0L)
    fun hasSession(ctx: Context): Boolean = refreshToken(ctx) != null && url(ctx) != null

    fun saveProject(ctx: Context, url: String, key: String) {
        prefs(ctx).edit().putString("url", url.trimEnd('/')).putString("key", key).apply()
    }

    fun saveTokens(ctx: Context, access: String, refresh: String, expiresInSec: Long) {
        prefs(ctx).edit()
            .putString("access", access)
            .putString("refresh", refresh)
            .putLong("access_exp", System.currentTimeMillis() + expiresInSec * 1000)
            .apply()
    }

    fun clearSession(ctx: Context) {
        prefs(ctx).edit().remove("access").remove("refresh").remove("access_exp").remove("snapshot").remove("pending").remove("hpending").apply()
    }

    // ---- snapshot

    fun snapshot(ctx: Context): JSONObject? =
        prefs(ctx).getString("snapshot", null)?.let { runCatching { JSONObject(it) }.getOrNull() }

    fun saveSnapshot(ctx: Context, json: String) {
        val snap = runCatching { JSONObject(json) }.getOrNull() ?: return
        prefs(ctx).edit()
            .putString("snapshot", json)
            .putLong("snapshot_at", System.currentTimeMillis())
            .apply()
        prunePending(ctx, snap)
        pruneHabitPending(ctx, snap)
    }

    fun snapshotAt(ctx: Context): Long = prefs(ctx).getLong("snapshot_at", 0L)

    // ---- to-dos ticked in the widget, until the snapshot agrees

    fun pending(ctx: Context): Map<Long, Boolean> {
        val raw = prefs(ctx).getString("pending", null) ?: return emptyMap()
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return emptyMap()
        return obj.keys().asSequence().associate { it.toLong() to obj.getBoolean(it) }
    }

    fun setPending(ctx: Context, id: Long, done: Boolean?) {
        val map = pending(ctx).toMutableMap()
        if (done == null) map.remove(id) else map[id] = done
        val obj = JSONObject()
        for ((k, v) in map) obj.put(k.toString(), v)
        prefs(ctx).edit().putString("pending", obj.toString()).apply()
    }

    /** Drops ticks the PC has applied (the snapshot now says the same). */
    private fun prunePending(ctx: Context, snap: JSONObject) {
        val pending = pending(ctx)
        if (pending.isEmpty()) return
        val todos = snap.optJSONArray("todos") ?: return
        val done = HashMap<Long, Boolean>()
        for (i in 0 until todos.length()) {
            val t = todos.optJSONObject(i) ?: continue
            done[t.optLong("id")] = t.optBoolean("done")
        }
        for ((id, want) in pending) {
            if (!done.containsKey(id) || done[id] == want) setPending(ctx, id, null)
        }
    }

    // ---- habit counts tapped in the widget ("id|day" → count), until the snapshot agrees

    fun habitPending(ctx: Context): Map<String, Int> {
        val raw = prefs(ctx).getString("hpending", null) ?: return emptyMap()
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return emptyMap()
        return obj.keys().asSequence().associateWith { obj.getInt(it) }
    }

    fun setHabitPending(ctx: Context, key: String, count: Int?) {
        val map = habitPending(ctx).toMutableMap()
        if (count == null) map.remove(key) else map[key] = count
        val obj = JSONObject()
        for ((k, v) in map) obj.put(k, v)
        prefs(ctx).edit().putString("hpending", obj.toString()).apply()
    }

    private fun pruneHabitPending(ctx: Context, snap: JSONObject) {
        val pending = habitPending(ctx)
        if (pending.isEmpty()) return
        val logs = snap.optJSONArray("habit_logs") ?: return
        val have = HashMap<String, Int>()
        for (i in 0 until logs.length()) {
            val l = logs.optJSONArray(i) ?: continue
            have["${l.optLong(0)}|${l.optString(1)}"] = l.optInt(2)
        }
        val today = java.time.LocalDate.now().toString()
        for ((k, want) in pending) {
            if ((have[k] ?: 0) == want || !k.endsWith(today)) setHabitPending(ctx, k, null)
        }
    }

    // ---- calendar widget: which month it shows (0 = this month)

    fun monthOffset(ctx: Context, widgetId: Int): Int = prefs(ctx).getInt("month_$widgetId", 0)
    fun setMonthOffset(ctx: Context, widgetId: Int, offset: Int) {
        prefs(ctx).edit().putInt("month_$widgetId", offset).apply()
    }
}
