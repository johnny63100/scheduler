package com.johnny.holmes

import android.content.Context
import android.content.Intent
import android.graphics.Paint
import android.widget.RemoteViews
import android.widget.RemoteViewsService

/** Rows of the habit widget. */
class HabitListService : RemoteViewsService() {
    override fun onGetViewFactory(intent: Intent): RemoteViewsFactory = Factory(applicationContext)

    private class Factory(private val ctx: Context) : RemoteViewsFactory {
        private var items: List<Habits.Habit> = emptyList()

        override fun onCreate() {}
        override fun onDestroy() {}
        override fun onDataSetChanged() { items = Habits.today(ctx) }
        override fun getCount(): Int = items.size
        override fun getViewTypeCount(): Int = 1
        override fun hasStableIds(): Boolean = true
        override fun getItemId(position: Int): Long = items.getOrNull(position)?.id ?: position.toLong()
        override fun getLoadingView(): RemoteViews? = null

        override fun getViewAt(position: Int): RemoteViews {
            val rv = RemoteViews(ctx.packageName, R.layout.habit_item)
            val h = items.getOrNull(position) ?: return rv
            val px = (26 * ctx.resources.displayMetrics.density).toInt()
            rv.setImageViewBitmap(R.id.stamp, Habits.stamp(ctx, h, px))
            rv.setTextViewText(R.id.name, h.title)
            rv.setInt(R.id.name, "setPaintFlags", if (h.done) Paint.STRIKE_THRU_TEXT_FLAG or Paint.ANTI_ALIAS_FLAG else Paint.ANTI_ALIAS_FLAG)
            rv.textColorRes(ctx, R.id.name, if (h.done) R.color.w_muted else R.color.w_text)
            rv.setTextViewText(R.id.progress, if (h.target > 1) "${h.count}/${h.target}${if (h.unit.isNotEmpty()) " " + h.unit else ""}" else "")
            rv.setOnClickFillInIntent(R.id.item, Intent().putExtra(HabitWidget.EXTRA_HABIT, h.id))
            return rv
        }
    }
}
