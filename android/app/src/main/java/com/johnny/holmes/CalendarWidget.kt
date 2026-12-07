package com.johnny.holmes

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.YearMonth
import java.time.format.DateTimeFormatter

/**
 * Month calendar widget: a month of Holmes events as coloured bars, like the PC calendar.
 * ‹ / › move a month, 오늘 comes back; tapping anywhere else opens the app.
 */
class CalendarWidget : AppWidgetProvider() {

    override fun onUpdate(ctx: Context, mgr: AppWidgetManager, ids: IntArray) {
        for (id in ids) render(ctx, mgr, id)
        // Every 30 minutes (and when added): fetch the latest snapshot, then redraw.
        val pending = goAsync()
        Thread {
            try {
                if (Sync.refreshSnapshot(ctx)) Sync.redrawAll(ctx)
            } finally {
                pending.finish()
            }
        }.start()
    }

    override fun onAppWidgetOptionsChanged(ctx: Context, mgr: AppWidgetManager, id: Int, options: Bundle) {
        render(ctx, mgr, id)
    }

    override fun onReceive(ctx: Context, intent: Intent) {
        val id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val step = when (intent.action) {
            ACTION_PREV -> -1
            ACTION_NEXT -> 1
            ACTION_TODAY -> 0
            else -> null
        }
        if (step != null && id != AppWidgetManager.INVALID_APPWIDGET_ID) {
            val now = Store.monthOffset(ctx, id)
            Store.setMonthOffset(ctx, id, if (step == 0) 0 else now + step)
            render(ctx, AppWidgetManager.getInstance(ctx), id)
            return
        }
        super.onReceive(ctx, intent)
    }

    companion object {
        private const val ACTION_PREV = "com.johnny.holmes.CAL_PREV"
        private const val ACTION_NEXT = "com.johnny.holmes.CAL_NEXT"
        private const val ACTION_TODAY = "com.johnny.holmes.CAL_TODAY"

        private const val TEXT = 0xFFECECF1.toInt()
        private const val FAINT = 0xFF5E6170.toInt()
        private const val RED = 0xFFFF6B6B.toInt()
        private const val BLUE = 0xFF7AA2FF.toInt()
        private const val ON_TODAY = 0xFF1C1D24.toInt()

        /** Korean public holidays (same list as the phone page). */
        private val HOLIDAYS = setOf("2025-01-01", "2025-01-27", "2025-01-28", "2025-01-29", "2025-01-30", "2025-03-01", "2025-03-03", "2025-05-05", "2025-05-06", "2025-06-03", "2025-06-06", "2025-08-15", "2025-10-03", "2025-10-05", "2025-10-06", "2025-10-07", "2025-10-08", "2025-10-09", "2025-12-25", "2026-01-01", "2026-02-16", "2026-02-17", "2026-02-18", "2026-03-01", "2026-03-02", "2026-05-01", "2026-05-05", "2026-05-24", "2026-05-25", "2026-06-03", "2026-06-06", "2026-07-17", "2026-08-15", "2026-08-17", "2026-09-24", "2026-09-25", "2026-09-26", "2026-10-03", "2026-10-05", "2026-10-09", "2026-12-25", "2027-01-01", "2027-02-06", "2027-02-07", "2027-02-08", "2027-02-09", "2027-03-01", "2027-05-01", "2027-05-03", "2027-05-05", "2027-05-13", "2027-06-06", "2027-07-17", "2027-07-19", "2027-08-15", "2027-08-16", "2027-09-14", "2027-09-15", "2027-09-16", "2027-10-03", "2027-10-04", "2027-10-09", "2027-10-11", "2027-12-25", "2027-12-27")

        private class Ev(val title: String, val first: LocalDate, val last: LocalDate, val color: Int, val allDay: Boolean, val start: LocalDateTime)

        private fun events(ctx: Context): List<Ev> {
            val arr = Store.snapshot(ctx)?.optJSONArray("events") ?: return emptyList()
            val out = ArrayList<Ev>()
            for (i in 0 until arr.length()) {
                val e = arr.optJSONObject(i) ?: continue
                if (e.optBoolean("cancelled")) continue
                val start = runCatching { LocalDateTime.parse(e.optString("start")) }.getOrNull() ?: continue
                val end = runCatching { LocalDateTime.parse(e.optString("end")) }.getOrNull() ?: start
                val allDay = e.optBoolean("all_day")
                var last = end.toLocalDate()
                // A timed event ending at midnight belongs to the day before.
                if (!allDay && end.toLocalTime().toSecondOfDay() == 0 && end.isAfter(start)) last = last.minusDays(1)
                if (last.isBefore(start.toLocalDate())) last = start.toLocalDate()
                val color = (e.optLong("color", 0xC3C8F4L) and 0xFFFFFFL).toInt() or 0xFF000000.toInt()
                out.add(Ev(e.optString("title"), start.toLocalDate(), last, color, allDay, start))
            }
            // Longer and all-day events first, then by start time (like the PC calendar).
            out.sortWith(compareBy<Ev>({ it.first }, { -(it.last.toEpochDay() - it.first.toEpochDay()) }, { !it.allDay }, { it.start }))
            return out
        }

        private fun openApp(ctx: Context): PendingIntent {
            val intent = Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            return PendingIntent.getActivity(ctx, 1, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }

        private fun step(ctx: Context, id: Int, action: String, code: Int): PendingIntent {
            val intent = Intent(ctx, CalendarWidget::class.java).setAction(action).putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
            return PendingIntent.getBroadcast(ctx, id * 10 + code, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }

        fun render(ctx: Context, mgr: AppWidgetManager, id: Int) {
            val pkg = ctx.packageName
            val rv = RemoteViews(pkg, R.layout.widget_calendar)
            val today = LocalDate.now()
            val offset = Store.monthOffset(ctx, id)
            val month = YearMonth.from(today).plusMonths(offset.toLong())
            rv.setTextViewText(
                R.id.title,
                if (month.year == today.year) "${month.monthValue}월" else "${month.year}년 ${month.monthValue}월",
            )
            rv.setViewVisibility(R.id.today, if (offset == 0) View.GONE else View.VISIBLE)
            rv.setOnClickPendingIntent(R.id.prev, step(ctx, id, ACTION_PREV, 1))
            rv.setOnClickPendingIntent(R.id.next, step(ctx, id, ACTION_NEXT, 2))
            rv.setOnClickPendingIntent(R.id.today, step(ctx, id, ACTION_TODAY, 3))
            rv.setOnClickPendingIntent(R.id.root, openApp(ctx))

            // Fewer bars per day on a short widget.
            val heightDp = mgr.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 300)
            val first = month.atDay(1)
            val start = first.minusDays((first.dayOfWeek.value % 7).toLong()) // Sunday first
            val weeks = ((first.dayOfWeek.value % 7) + month.lengthOfMonth() + 6) / 7
            val slots = when {
                heightDp / weeks >= 58 -> 3
                heightDp / weeks >= 44 -> 2
                else -> 1
            }

            val evs = events(ctx)
            val snapshot = Store.snapshot(ctx)
            rv.removeAllViews(R.id.grid)
            for (w in 0 until weeks) {
                val row = RemoteViews(pkg, R.layout.cal_row)
                for (d in 0 until 7) {
                    val day = start.plusDays((w * 7 + d).toLong())
                    row.addView(R.id.row, cell(ctx, day, month, today, d, evs, slots))
                }
                rv.addView(R.id.grid, row)
            }

            val status = when {
                snapshot == null && !Store.hasSession(ctx) -> "Holmes 앱을 열고 로그인해 주세요"
                snapshot == null -> "불러오는 중…"
                else -> null
            }
            rv.setViewVisibility(R.id.status, if (status == null) View.GONE else View.VISIBLE)
            if (status != null) rv.setTextViewText(R.id.status, status)
            mgr.updateAppWidget(id, rv)
        }

        private fun cell(ctx: Context, day: LocalDate, month: YearMonth, today: LocalDate, dow: Int, evs: List<Ev>, slots: Int): RemoteViews {
            val c = RemoteViews(ctx.packageName, R.layout.cal_cell)
            val inMonth = YearMonth.from(day) == month
            val key = day.format(DateTimeFormatter.ISO_LOCAL_DATE)
            c.setTextViewText(R.id.day, day.dayOfMonth.toString())
            val dayColor = when {
                day == today -> ON_TODAY
                !inMonth -> FAINT
                dow == 0 || key in HOLIDAYS -> RED
                dow == 6 -> BLUE
                else -> TEXT
            }
            c.setTextColor(R.id.day, dayColor)
            if (day == today) c.setInt(R.id.day, "setBackgroundResource", R.drawable.today_bg)

            val on = evs.filter { !day.isBefore(it.first) && !day.isAfter(it.last) }
            val chipIds = intArrayOf(R.id.e1, R.id.e2, R.id.e3)
            val shown = if (on.size > slots) slots - 1 else on.size
            for (i in chipIds.indices) {
                val chip = chipIds[i]
                when {
                    i < shown -> {
                        val e = on[i]
                        // The title on the first day and at the start of each week; the bar continues after.
                        val label = if (day == e.first || dow == 0) e.title else " "
                        c.setTextViewText(chip, label)
                        c.setTextColor(chip, if (inMonth) ON_TODAY else 0x991C1D24.toInt())
                        c.setInt(chip, "setBackgroundColor", if (inMonth) e.color else (e.color and 0x00FFFFFF) or 0x66000000)
                        c.setViewVisibility(chip, View.VISIBLE)
                    }
                    i == shown && on.size > shown && i < slots -> {
                        c.setTextViewText(chip, "+${on.size - shown}")
                        c.setTextColor(chip, if (inMonth) TEXT else FAINT)
                        c.setInt(chip, "setBackgroundColor", 0)
                        c.setViewVisibility(chip, View.VISIBLE)
                    }
                    else -> c.setViewVisibility(chip, View.GONE)
                }
            }
            return c
        }
    }
}
