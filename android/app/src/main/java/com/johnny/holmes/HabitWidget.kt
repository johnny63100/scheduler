package com.johnny.holmes

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.RemoteViews
import android.widget.Toast
import java.time.LocalDate

/**
 * Habit widget: today's habits. A tap ticks a habit (or adds one more glass, starting over
 * after the target) and sends the count to the PC through Supabase; ↻ refreshes.
 */
class HabitWidget : AppWidgetProvider() {

    override fun onUpdate(ctx: Context, mgr: AppWidgetManager, ids: IntArray) {
        for (id in ids) render(ctx, mgr, id)
        val result = goAsync()
        Thread {
            try { if (Sync.refreshSnapshot(ctx)) Sync.redrawAll(ctx) } finally { result.finish() }
        }.start()
    }

    override fun onReceive(ctx: Context, intent: Intent) {
        when (intent.action) {
            ACTION_TAP -> {
                val id = intent.getLongExtra(EXTRA_HABIT, -1L)
                if (id < 0) return
                val h = Habits.today(ctx).firstOrNull { it.id == id } ?: return
                val next = when {
                    h.target <= 1 -> if (h.done) 0 else 1
                    h.count >= h.target -> 0
                    else -> h.count + 1
                }
                val day = LocalDate.now().toString()
                val key = "$id|$day"
                val before = Store.habitPending(ctx)[key]
                Store.setHabitPending(ctx, key, next)
                Sync.redrawAll(ctx)
                val result = goAsync()
                Thread {
                    try {
                        if (!Sync.sendHabitCount(ctx, id, day, next)) {
                            Store.setHabitPending(ctx, key, before)
                            Sync.redrawAll(ctx)
                            android.os.Handler(android.os.Looper.getMainLooper()).post {
                                Toast.makeText(ctx, "보내지 못함 · 앱 로그인 확인", Toast.LENGTH_LONG).show()
                            }
                        }
                    } finally {
                        result.finish()
                    }
                }.start()
            }
            ACTION_REFRESH -> {
                val result = goAsync()
                Thread {
                    try { if (Sync.refreshSnapshot(ctx)) Sync.redrawAll(ctx) } finally { result.finish() }
                }.start()
            }
            else -> super.onReceive(ctx, intent)
        }
    }

    companion object {
        const val ACTION_TAP = "com.johnny.holmes.HABIT_TAP"
        private const val ACTION_REFRESH = "com.johnny.holmes.HABIT_REFRESH"
        const val EXTRA_HABIT = "habit"

        fun render(ctx: Context, mgr: AppWidgetManager, id: Int) {
            val rv = RemoteViews(ctx.packageName, R.layout.widget_habit)
            val all = Habits.today(ctx)
            rv.setTextViewText(R.id.count, if (all.isEmpty()) "" else "${all.count { it.done }}/${all.size}")

            val adapter = Intent(ctx, HabitListService::class.java).putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
            adapter.data = Uri.parse(adapter.toUri(Intent.URI_INTENT_SCHEME))
            @Suppress("DEPRECATION")
            rv.setRemoteAdapter(R.id.list, adapter)
            rv.setEmptyView(R.id.list, R.id.empty)
            val snap = Store.snapshot(ctx)
            rv.setTextViewText(
                R.id.empty,
                when {
                    snap == null && !Store.hasSession(ctx) -> "Holmes 앱에서 로그인"
                    snap == null -> "불러오는 중…"
                    snap.optJSONArray("habits") == null -> "PC 앱 업데이트 후 표시"
                    else -> "오늘 습관 없음"
                },
            )
            val tap = Intent(ctx, HabitWidget::class.java).setAction(ACTION_TAP)
            rv.setPendingIntentTemplate(R.id.list, PendingIntent.getBroadcast(ctx, 500 + id, tap, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE))
            val refresh = Intent(ctx, HabitWidget::class.java).setAction(ACTION_REFRESH)
            rv.setOnClickPendingIntent(R.id.refresh, PendingIntent.getBroadcast(ctx, 600 + id, refresh, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
            val open = Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra(MainActivity.EXTRA_TAB, "todos/habits")
            rv.setOnClickPendingIntent(R.id.title, PendingIntent.getActivity(ctx, 700 + id, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
            mgr.updateAppWidget(id, rv)
        }
    }
}
