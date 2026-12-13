package com.johnny.holmes

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.view.View
import android.widget.RemoteViews
import android.widget.Toast
import org.json.JSONObject
import java.time.LocalDate

/**
 * To-do widget: open to-dos (overdue and today first). Tapping one ticks it right away and
 * sends the tick to the PC through Supabase, like the phone page; ↻ refreshes, + opens the app.
 */
class TodoWidget : AppWidgetProvider() {

    override fun onUpdate(ctx: Context, mgr: AppWidgetManager, ids: IntArray) {
        for (id in ids) render(ctx, mgr, id)
        refreshInBackground(ctx)
    }

    override fun onReceive(ctx: Context, intent: Intent) {
        when (intent.action) {
            ACTION_TOGGLE -> {
                val id = intent.getLongExtra(EXTRA_TODO, -1L)
                if (id < 0) return
                val done = intent.getBooleanExtra(EXTRA_DONE, true)
                Store.setPending(ctx, id, done)
                Sync.redrawAll(ctx)
                val result = goAsync()
                Thread {
                    try {
                        if (!Sync.sendTodoDone(ctx, id, done)) {
                            Store.setPending(ctx, id, null)
                            Sync.redrawAll(ctx)
                            android.os.Handler(android.os.Looper.getMainLooper()).post {
                                Toast.makeText(ctx, "체크를 보내지 못했어요. 앱에서 로그인됐는지 확인해 주세요", Toast.LENGTH_LONG).show()
                            }
                        }
                    } finally {
                        result.finish()
                    }
                }.start()
            }
            ACTION_REFRESH -> refreshInBackground(ctx)
            else -> super.onReceive(ctx, intent)
        }
    }

    private fun refreshInBackground(ctx: Context) {
        val result = goAsync()
        Thread {
            try {
                if (Sync.refreshSnapshot(ctx)) Sync.redrawAll(ctx)
            } finally {
                result.finish()
            }
        }.start()
    }

    companion object {
        const val ACTION_TOGGLE = "com.johnny.holmes.TODO_TOGGLE"
        private const val ACTION_REFRESH = "com.johnny.holmes.TODO_REFRESH"
        const val EXTRA_TODO = "todo"
        const val EXTRA_DONE = "done"

        class Item(val id: Long, val title: String, val due: String?, val dueTime: String?, val done: Boolean)

        /** Open top-level to-dos, plus ones ticked here until the PC confirms them. */
        fun items(ctx: Context): List<Item> {
            val arr = Store.snapshot(ctx)?.optJSONArray("todos") ?: return emptyList()
            val pending = Store.pending(ctx)
            val out = ArrayList<Item>()
            for (i in 0 until arr.length()) {
                val t: JSONObject = arr.optJSONObject(i) ?: continue
                if (!t.isNull("parent_id")) continue
                // Goals and pins live on the goals page, not in the to-do list.
                if (t.optString("kind", "task") != "task") continue
                val id = t.optLong("id")
                val done = pending[id] ?: t.optBoolean("done")
                if (t.optBoolean("done") && !pending.containsKey(id)) continue
                val due = if (t.isNull("due")) null else t.optString("due").ifEmpty { null }
                val time = if (t.isNull("due_time")) null else t.optString("due_time").ifEmpty { null }
                out.add(Item(id, t.optString("title"), due, time, done))
            }
            // Dated ones first (earliest first), undated after; then by time.
            out.sortWith(compareBy<Item>({ it.due == null }, { it.due ?: "" }, { it.dueTime ?: "99:99" }, { it.id }))
            return out
        }

        private fun openApp(ctx: Context, code: Int, tab: String?): PendingIntent {
            val intent = Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (tab != null) intent.putExtra(MainActivity.EXTRA_TAB, tab)
            return PendingIntent.getActivity(ctx, code, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }

        fun render(ctx: Context, mgr: AppWidgetManager, id: Int) {
            val rv = RemoteViews(ctx.packageName, R.layout.widget_todo)
            val all = items(ctx)
            val open = all.count { !it.done }
            val today = LocalDate.now().toString()
            val dueToday = all.count { !it.done && it.due != null && it.due <= today }
            rv.setTextViewText(R.id.count, if (dueToday > 0) "오늘 $dueToday · 전체 $open" else if (open > 0) "$open" else "")

            val adapter = Intent(ctx, TodoListService::class.java)
                .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
            adapter.data = Uri.parse(adapter.toUri(Intent.URI_INTENT_SCHEME))
            @Suppress("DEPRECATION")
            rv.setRemoteAdapter(R.id.list, adapter)
            rv.setEmptyView(R.id.list, R.id.empty)
            rv.setTextViewText(
                R.id.empty,
                when {
                    Store.snapshot(ctx) == null && !Store.hasSession(ctx) -> "Holmes 앱을 열고 로그인해 주세요"
                    Store.snapshot(ctx) == null -> "불러오는 중…"
                    else -> "할 일을 다 했어요 🎉"
                },
            )

            val toggle = Intent(ctx, TodoWidget::class.java).setAction(ACTION_TOGGLE)
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
            rv.setPendingIntentTemplate(R.id.list, PendingIntent.getBroadcast(ctx, 100 + id, toggle, flags))

            val refresh = Intent(ctx, TodoWidget::class.java).setAction(ACTION_REFRESH)
            rv.setOnClickPendingIntent(
                R.id.refresh,
                PendingIntent.getBroadcast(ctx, 200 + id, refresh, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE),
            )
            rv.setOnClickPendingIntent(R.id.add, openApp(ctx, 300 + id, "todos"))
            rv.setOnClickPendingIntent(R.id.title, openApp(ctx, 400 + id, "todos"))
            mgr.updateAppWidget(id, rv)
        }

        fun redraw(ctx: Context) {
            val mgr = AppWidgetManager.getInstance(ctx)
            val ids = mgr.getAppWidgetIds(ComponentName(ctx, TodoWidget::class.java))
            for (id in ids) render(ctx, mgr, id)
            mgr.notifyAppWidgetViewDataChanged(ids, R.id.list)
        }
    }
}
