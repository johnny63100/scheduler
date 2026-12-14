package com.johnny.holmes

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.os.Build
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


        /** Korean public holidays (same list as the phone page). */
        private val HOLIDAYS = setOf("2025-01-01", "2025-01-27", "2025-01-28", "2025-01-29", "2025-01-30", "2025-03-01", "2025-03-03", "2025-05-05", "2025-05-06", "2025-06-03", "2025-06-06", "2025-08-15", "2025-10-03", "2025-10-05", "2025-10-06", "2025-10-07", "2025-10-08", "2025-10-09", "2025-12-25", "2026-01-01", "2026-02-16", "2026-02-17", "2026-02-18", "2026-03-01", "2026-03-02", "2026-05-01", "2026-05-05", "2026-05-24", "2026-05-25", "2026-06-03", "2026-06-06", "2026-07-17", "2026-08-15", "2026-08-17", "2026-09-24", "2026-09-25", "2026-09-26", "2026-10-03", "2026-10-05", "2026-10-09", "2026-12-25", "2027-01-01", "2027-02-06", "2027-02-07", "2027-02-08", "2027-02-09", "2027-03-01", "2027-05-01", "2027-05-03", "2027-05-05", "2027-05-13", "2027-06-06", "2027-07-17", "2027-07-19", "2027-08-15", "2027-08-16", "2027-09-14", "2027-09-15", "2027-09-16", "2027-10-03", "2027-10-04", "2027-10-09", "2027-10-11", "2027-12-25", "2027-12-27")

        private class Ev(val title: String, val first: LocalDate, val last: LocalDate, val color: Int, val allDay: Boolean, val start: LocalDateTime)

        private fun events(ctx: Context): List<Ev> {
            val snap = Store.snapshot(ctx) ?: return emptyList()
            val arr = snap.optJSONArray("events") ?: return emptyList()
            // Like the app: a tagged event takes its first tag's colour.
            val tagColor = HashMap<Long, Long>()
            snap.optJSONArray("tags")?.let { tags ->
                for (i in 0 until tags.length()) tags.optJSONObject(i)?.let { tagColor[it.optLong("id")] = it.optLong("color") }
            }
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
                val firstTag = e.optJSONArray("tags")?.takeIf { it.length() > 0 }?.optLong(0)
                val raw = firstTag?.let { tagColor[it] } ?: e.optLong("color", 0xC3C8F4L)
                val color = (raw and 0xFFFFFFL).toInt() or 0xFF000000.toInt()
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
            rv.setTextViewText(R.id.today_num, today.dayOfMonth.toString())
            rv.setOnClickPendingIntent(R.id.prev, step(ctx, id, ACTION_PREV, 1))
            rv.setOnClickPendingIntent(R.id.next, step(ctx, id, ACTION_NEXT, 2))
            rv.setOnClickPendingIntent(R.id.today, step(ctx, id, ACTION_TODAY, 3))
            rv.setOnClickPendingIntent(R.id.root, openApp(ctx))

            // Fewer bars per day on a short widget.
            val heightDp = mgr.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 300)
            val first = month.atDay(1)
            val start = first.minusDays((first.dayOfWeek.value - 1).toLong()) // Monday first
            val weeks = ((first.dayOfWeek.value - 1) + month.lengthOfMonth() + 6) / 7
            // Bars per day that fit the widget's height (a row is the date + 18dp per bar).
            val rowDp = (heightDp - 80) / weeks
            val slots = ((rowDp - 28) / 18).coerceIn(1, 3)

            val evs = events(ctx)
            val snapshot = Store.snapshot(ctx)
            rv.removeAllViews(R.id.grid)
            for (w in 0 until weeks) {
                val row = RemoteViews(pkg, R.layout.cal_row)
                val weekStart = start.plusDays((w * 7).toLong())
                val lanes = lanes(evs, weekStart)
                for (d in 0 until 7) {
                    val day = weekStart.plusDays(d.toLong())
                    row.addView(R.id.row, cell(ctx, day, month, today, d, lanes, slots))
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

        /**
         * Puts the week's events in rows ("lanes") like the app's calendar: a multi-day event keeps
         * the same row on every day of the week, so its bar reads as one piece.
         */
        private fun lanes(evs: List<Ev>, weekStart: LocalDate): List<List<Ev>> {
            val weekEnd = weekStart.plusDays(6)
            val out = ArrayList<ArrayList<Ev>>()
            for (e in evs) {
                if (e.last.isBefore(weekStart) || e.first.isAfter(weekEnd)) continue
                val lane = out.firstOrNull { l -> l.none { o -> !o.last.isBefore(e.first) && !o.first.isAfter(e.last) } }
                if (lane != null) lane.add(e) else out.add(arrayListOf(e))
            }
            return out
        }

        private val CHIPS = intArrayOf(R.id.e1, R.id.e2, R.id.e3)

        private fun cell(ctx: Context, day: LocalDate, month: YearMonth, today: LocalDate, dow: Int, lanes: List<List<Ev>>, slots: Int): RemoteViews {
            val c = RemoteViews(ctx.packageName, R.layout.cal_cell)
            val inMonth = YearMonth.from(day) == month
            val key = day.format(DateTimeFormatter.ISO_LOCAL_DATE)
            val red = day.dayOfWeek == java.time.DayOfWeek.SUNDAY || key in HOLIDAYS
            c.setTextViewText(R.id.day, day.dayOfMonth.toString())
            val dayColor = when {
                day == today -> R.color.w_on_today
                red -> if (inMonth) R.color.w_red else R.color.w_red_faint
                day.dayOfWeek == java.time.DayOfWeek.SATURDAY -> if (inMonth) R.color.w_blue else R.color.w_blue_faint
                else -> if (inMonth) R.color.w_text else R.color.w_faint
            }
            c.textColorRes(ctx, R.id.day, dayColor)
            if (day == today) c.setInt(R.id.day, "setBackgroundResource", R.drawable.today_bg)

            // Lane i → bar i; an empty lane keeps its space so bars line up across the week.
            val onDay = lanes.map { l -> l.firstOrNull { !day.isBefore(it.first) && !day.isAfter(it.last) } }
            val total = onDay.count { it != null }
            val lastUsed = onDay.indexOfLast { it != null }
            val hidden = if (lastUsed >= slots) onDay.drop(slots - 1).count { it != null } else 0
            for (i in CHIPS.indices) {
                val chip = CHIPS[i]
                val e = onDay.getOrNull(i)
                when {
                    i >= slots || (i > lastUsed && hidden == 0) -> c.setViewVisibility(chip, View.GONE)
                    hidden > 0 && i == slots - 1 -> {
                        c.setTextViewText(chip, "+$hidden")
                        c.textColorRes(ctx, chip, R.color.w_muted)
                        c.setInt(chip, "setBackgroundColor", 0)
                        c.setViewVisibility(chip, View.VISIBLE)
                    }
                    e == null -> c.setViewVisibility(chip, View.INVISIBLE)
                    else -> {
                        val starts = day == e.first || dow == 0
                        val ends = day == e.last || dow == 6
                        c.setTextViewText(chip, if (starts) e.title else "")
                        c.textColorRes(ctx, chip, if (inMonth) R.color.w_text else R.color.w_muted)
                        val shape = when {
                            starts && ends -> R.drawable.chip_single
                            starts -> R.drawable.chip_start
                            ends -> R.drawable.chip_end
                            else -> R.drawable.chip_mid
                        }
                        val color = if (inMonth) e.color else (e.color and 0x00FFFFFF) or 0x77000000
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                            // Rounded bar in the event's colour.
                            c.setInt(chip, "setBackgroundResource", shape)
                            c.setColorStateList(chip, "setBackgroundTintList", ColorStateList.valueOf(color))
                        } else {
                            // Older Android: a faint wash of the colour.
                            c.setInt(chip, "setBackgroundColor", (color and 0x00FFFFFF) or 0x40000000)
                        }
                        c.setViewVisibility(chip, View.VISIBLE)
                    }
                }
            }
            if (total == 0) for (chip in CHIPS) c.setViewVisibility(chip, View.GONE)
            return c
        }
    }
}
