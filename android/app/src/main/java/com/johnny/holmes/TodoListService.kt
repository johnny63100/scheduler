package com.johnny.holmes

import android.content.Context
import android.content.Intent
import android.graphics.Paint
import android.view.View
import android.widget.RemoteViews
import android.widget.RemoteViewsService
import java.time.LocalDate
import java.time.LocalTime

/** Rows of the to-do widget's list. */
class TodoListService : RemoteViewsService() {
    override fun onGetViewFactory(intent: Intent): RemoteViewsFactory = Factory(applicationContext)

    private class Factory(private val ctx: Context) : RemoteViewsFactory {
        private var items: List<TodoWidget.Companion.Item> = emptyList()

        override fun onCreate() {}
        override fun onDestroy() {}
        override fun onDataSetChanged() {
            items = TodoWidget.items(ctx)
        }

        override fun getCount(): Int = items.size
        override fun getViewTypeCount(): Int = 1
        override fun hasStableIds(): Boolean = true
        override fun getItemId(position: Int): Long = items.getOrNull(position)?.id ?: position.toLong()
        override fun getLoadingView(): RemoteViews? = null

        override fun getViewAt(position: Int): RemoteViews {
            val rv = RemoteViews(ctx.packageName, R.layout.todo_item)
            val t = items.getOrNull(position) ?: return rv
            rv.setTextViewText(R.id.name, t.title)
            rv.setImageViewResource(R.id.check, if (t.done) R.drawable.ic_box_checked else R.drawable.ic_box)
            rv.setInt(
                R.id.name,
                "setPaintFlags",
                if (t.done) Paint.STRIKE_THRU_TEXT_FLAG or Paint.ANTI_ALIAS_FLAG else Paint.ANTI_ALIAS_FLAG,
            )
            rv.setTextColor(R.id.name, if (t.done) 0xFF6B6E7C.toInt() else 0xFFECECF1.toInt())

            val label = dueLabel(t)
            if (label == null) {
                rv.setViewVisibility(R.id.due, View.GONE)
            } else {
                rv.setViewVisibility(R.id.due, View.VISIBLE)
                rv.setTextViewText(R.id.due, label.first)
                rv.setTextColor(R.id.due, if (label.second) 0xFFFF6B6B.toInt() else 0xFF8A8D9C.toInt())
            }

            val fill = Intent()
                .putExtra(TodoWidget.EXTRA_TODO, t.id)
                .putExtra(TodoWidget.EXTRA_DONE, !t.done)
            rv.setOnClickFillInIntent(R.id.item, fill)
            return rv
        }

        /** "오늘 18:00", "12/9", "12/3 · 지남" (late ones in red). */
        private fun dueLabel(t: TodoWidget.Companion.Item): Pair<String, Boolean>? {
            val due = t.due?.let { runCatching { LocalDate.parse(it) }.getOrNull() } ?: return null
            val today = LocalDate.now()
            val time = t.dueTime?.take(5)
            val late = !t.done && (due.isBefore(today) ||
                (due == today && time != null && runCatching { LocalTime.parse(time).isBefore(LocalTime.now()) }.getOrDefault(false)))
            val day = when (due) {
                today -> "오늘"
                today.plusDays(1) -> "내일"
                else -> "${due.monthValue}/${due.dayOfMonth}"
            }
            val text = listOfNotNull(day, time).joinToString(" ") + if (late) " · 지남" else ""
            return text to late
        }
    }
}
