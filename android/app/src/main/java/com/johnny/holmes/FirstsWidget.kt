package com.johnny.holmes

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.view.View
import android.widget.RemoteViews
import java.time.LocalDate

/** 처음 100 widget: this year's count out of 100 and the grid filling up. Tap opens the list. */
class FirstsWidget : AppWidgetProvider() {

    override fun onUpdate(ctx: Context, mgr: AppWidgetManager, ids: IntArray) {
        for (id in ids) render(ctx, mgr, id)
        val result = goAsync()
        Thread {
            try { if (Sync.refreshSnapshot(ctx)) Sync.redrawAll(ctx) } finally { result.finish() }
        }.start()
    }

    companion object {
        fun render(ctx: Context, mgr: AppWidgetManager, id: Int) {
            val rv = RemoteViews(ctx.packageName, R.layout.widget_firsts)
            val done = Habits.firstsThisYear(ctx)
            rv.setTextViewText(R.id.year, LocalDate.now().year.toString())
            if (done == null) {
                rv.setTextViewText(R.id.count, "–")
                rv.setViewVisibility(R.id.grid, View.GONE)
            } else {
                rv.setTextViewText(R.id.count, done.coerceAtMost(100).toString())
                rv.setViewVisibility(R.id.grid, View.VISIBLE)
                val px = (150 * ctx.resources.displayMetrics.density).toInt()
                rv.setImageViewBitmap(R.id.grid, Habits.firstsGrid(ctx, done.coerceAtMost(100), px))
            }
            val open = Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra(MainActivity.EXTRA_TAB, "todos/firsts")
            rv.setOnClickPendingIntent(R.id.root, PendingIntent.getActivity(ctx, 800 + id, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
            mgr.updateAppWidget(id, rv)
        }
    }
}
