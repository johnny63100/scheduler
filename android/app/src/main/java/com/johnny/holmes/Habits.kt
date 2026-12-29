package com.johnny.holmes

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import org.json.JSONObject
import java.time.LocalDate

/** Habits and 처음 100 from the snapshot, for the widgets (same rules as the phone page). */
object Habits {
    private val PALETTE = intArrayOf(0xc3c8f4, 0xbfe3ee, 0xc4e3cc, 0xf6ebb8, 0xf8d6c0, 0xf3c6d2, 0xdccaef, 0xbfe2df, 0xd6dde2)

    class Habit(val id: Long, val title: String, val color: Int, val target: Int, val unit: String, val count: Int) {
        val done get() = count >= target
    }

    /** Today's habits (active, due today) with today's count, the widget's own taps included. */
    fun today(ctx: Context): List<Habit> {
        val snap = Store.snapshot(ctx) ?: return emptyList()
        val arr = snap.optJSONArray("habits") ?: return emptyList()
        val day = LocalDate.now()
        val dayStr = day.toString()
        val weekday = day.dayOfWeek.value % 7 // 0 = Sunday
        val counts = HashMap<Long, Int>()
        snap.optJSONArray("habit_logs")?.let { logs ->
            for (i in 0 until logs.length()) {
                val l = logs.optJSONArray(i) ?: continue
                if (l.optString(1) == dayStr) counts[l.optLong(0)] = l.optInt(2)
            }
        }
        val pending = Store.habitPending(ctx)
        val groups = HashMap<Long, Int>()
        snap.optJSONArray("todo_groups")?.let { g ->
            for (i in 0 until g.length()) g.optJSONObject(i)?.let { groups[it.optLong("id")] = it.optInt("color") }
        }
        val out = ArrayList<Habit>()
        for (i in 0 until arr.length()) {
            val h: JSONObject = arr.optJSONObject(i) ?: continue
            if (!h.optBoolean("active", true)) continue
            val days = h.optJSONArray("weekdays")
            if (days != null && days.length() > 0 && (0 until days.length()).none { days.optInt(it) == weekday }) continue
            val id = h.optLong("id")
            val color = when {
                !h.isNull("color") -> h.optInt("color")
                !h.isNull("group_id") && groups.containsKey(h.optLong("group_id")) -> groups[h.optLong("group_id")]!!
                else -> PALETTE[(id % PALETTE.size).toInt()]
            }
            val count = pending["$id|$dayStr"] ?: counts[id] ?: 0
            out.add(Habit(id, h.optString("title"), color or 0xff000000.toInt(), h.optInt("target", 1).coerceAtLeast(1), h.optString("unit"), count))
        }
        return out
    }

    /** A stamp: a ring in the habit's colour, filled as far as today's count goes. */
    fun stamp(ctx: Context, h: Habit, sizePx: Int): Bitmap {
        val bmp = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        val c = Canvas(bmp)
        val p = Paint(Paint.ANTI_ALIAS_FLAG)
        val stroke = sizePx * 0.07f
        val r = RectF(stroke, stroke, sizePx - stroke, sizePx - stroke)
        val f = (h.count.toFloat() / h.target).coerceIn(0f, 1f)
        p.style = Paint.Style.FILL
        p.color = h.color
        if (f >= 1f) c.drawOval(r, p) else if (f > 0f) c.drawArc(r, -90f, 360f * f, true, p)
        p.style = Paint.Style.STROKE
        p.strokeWidth = stroke
        p.color = mix(h.color, ctx.getColor(R.color.w_text), 0.35f)
        c.drawOval(r, p)
        if (f >= 1f) {
            p.color = mix(h.color, 0xff1e2232.toInt(), 0.75f)
            p.strokeWidth = sizePx * 0.09f
            p.strokeCap = Paint.Cap.ROUND
            p.strokeJoin = Paint.Join.ROUND
            val s = sizePx.toFloat()
            val path = android.graphics.Path().apply { moveTo(s * 0.3f, s * 0.52f); lineTo(s * 0.44f, s * 0.66f); lineTo(s * 0.71f, s * 0.37f) }
            c.drawPath(path, p)
        }
        return bmp
    }

    private fun mix(a: Int, b: Int, t: Float): Int {
        fun ch(x: Int, s: Int) = (x shr s) and 0xff
        fun m(s: Int) = (ch(a, s) * (1 - t) + ch(b, s) * t).toInt()
        return (0xff shl 24) or (m(16) shl 16) or (m(8) shl 8) or m(0)
    }

    // ---- 처음 100

    /** How many first-time things were done this year. */
    fun firstsThisYear(ctx: Context): Int? {
        val arr = Store.snapshot(ctx)?.optJSONArray("firsts") ?: return null
        val year = LocalDate.now().year.toString()
        return (0 until arr.length()).count {
            val f = arr.optJSONObject(it)
            f != null && f.optBoolean("done") && f.optString("done_on").startsWith(year)
        }
    }

    /** The 10×10 grid: done cells inked in order, the next one outlined. */
    fun firstsGrid(ctx: Context, done: Int, sizePx: Int): Bitmap {
        val bmp = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        val c = Canvas(bmp)
        val p = Paint(Paint.ANTI_ALIAS_FLAG)
        val gap = sizePx * 0.012f
        val cell = (sizePx - gap * 9) / 10f
        val ink = ctx.getColor(R.color.w_text)
        val empty = ctx.getColor(R.color.w_btn)
        for (i in 0 until 100) {
            val x = (i % 10) * (cell + gap)
            val y = (i / 10) * (cell + gap)
            val r = RectF(x, y, x + cell, y + cell)
            when {
                i < done -> { p.style = Paint.Style.FILL; p.color = ink; c.drawRect(r, p) }
                i == done -> {
                    p.style = Paint.Style.STROKE; p.strokeWidth = cell * 0.08f; p.color = ink
                    r.inset(p.strokeWidth / 2, p.strokeWidth / 2); c.drawRect(r, p)
                }
                else -> { p.style = Paint.Style.FILL; p.color = empty; c.drawRect(r, p) }
            }
        }
        return bmp
    }
}
