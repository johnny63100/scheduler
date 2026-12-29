package com.johnny.holmes

import android.content.Context
import androidx.health.connect.client.HealthConnectClient
import androidx.health.connect.client.permission.HealthPermission
import androidx.health.connect.client.records.ActiveCaloriesBurnedRecord
import androidx.health.connect.client.records.ExerciseSessionRecord
import androidx.health.connect.client.records.MealType
import androidx.health.connect.client.records.NutritionRecord
import androidx.health.connect.client.records.StepsRecord
import androidx.health.connect.client.request.AggregateGroupByPeriodRequest
import androidx.health.connect.client.request.AggregateRequest
import androidx.health.connect.client.request.ReadRecordsRequest
import androidx.health.connect.client.time.TimeRangeFilter
import org.json.JSONObject
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.Period
import java.time.ZoneId
import kotlin.reflect.KClass

/**
 * Samsung Health → Health Connect → nora_inbox. Workouts and meals go as save_workout /
 * save_meal with their Health Connect id (the PC updates the row it made before, so nothing
 * comes in twice); steps go as one set_steps per day. Only what is new or changed since the
 * last sync is sent, but the last two weeks are always looked at again, because Samsung Health
 * can hand records to Health Connect late.
 */
object HealthSync {
    val PERMISSIONS = setOf(
        HealthPermission.getReadPermission(ExerciseSessionRecord::class),
        HealthPermission.getReadPermission(NutritionRecord::class),
        HealthPermission.getReadPermission(StepsRecord::class),
        HealthPermission.getReadPermission(ActiveCaloriesBurnedRecord::class),
    )
    const val BACKGROUND = HealthPermission.PERMISSION_READ_HEALTH_DATA_IN_BACKGROUND

    class Result(val ok: Boolean, val message: String)

    fun available(ctx: Context): Boolean =
        HealthConnectClient.getSdkStatus(ctx) == HealthConnectClient.SDK_AVAILABLE

    suspend fun granted(ctx: Context): Set<String> =
        if (!available(ctx)) emptySet() else HealthConnectClient.getOrCreate(ctx).permissionController.getGrantedPermissions()

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("holmes_health", Context.MODE_PRIVATE)

    /** What the sync screen shows: when it last ran and what it found. */
    class Status(val at: Long, val auto: Boolean, val workouts: Int, val meals: Int, val stepDays: Int, val sent: Int, val error: String?)

    fun status(ctx: Context): Status? {
        val p = prefs(ctx)
        val at = p.getLong("at", 0L)
        if (at == 0L) return null
        return Status(at, p.getBoolean("auto", false), p.getInt("workouts", 0), p.getInt("meals", 0), p.getInt("steps", 0), p.getInt("sent", 0), p.getString("error", null))
    }

    private fun saveStatus(ctx: Context, auto: Boolean, workouts: Int, meals: Int, stepDays: Int, sent: Int, error: String?) {
        prefs(ctx).edit()
            .putLong("at", System.currentTimeMillis()).putBoolean("auto", auto)
            .putInt("workouts", workouts).putInt("meals", meals).putInt("steps", stepDays).putInt("sent", sent)
            .putString("error", error)
            .apply()
    }

    /** Health Connect id → "lastModified|date" for records already sent; date → steps sent. */
    private fun sent(ctx: Context, key: String): JSONObject =
        runCatching { prefs(ctx).getString(key, null) }.getOrNull()?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()

    suspend fun run(ctx: Context, auto: Boolean): Result {
        if (!Store.hasSession(ctx)) return fail(ctx, auto, "Holmes 로그인 필요")
        if (!available(ctx)) return fail(ctx, auto, "Health Connect 없음")
        val client = HealthConnectClient.getOrCreate(ctx)
        val have = client.permissionController.getGrantedPermissions()
        if (!have.containsAll(PERMISSIONS - HealthPermission.getReadPermission(ActiveCaloriesBurnedRecord::class))) {
            return fail(ctx, auto, "권한 필요")
        }
        val zone = ZoneId.systemDefault()
        val today = LocalDate.now(zone)
        // Two weeks every time: Samsung Health can be days late, and only changes are sent.
        val from = today.minusDays(14)
        val start = from.atStartOfDay(zone).toInstant()
        val end = Instant.now()
        val range = TimeRangeFilter.between(start, end)
        val withCalories = have.contains(HealthPermission.getReadPermission(ActiveCaloriesBurnedRecord::class))

        val out = ArrayList<Pair<String, JSONObject>>()
        val sentRecords = sent(ctx, "sent_records")
        val newMarks = HashMap<String, String>()

        // Workouts.
        val sessions = readAll(client, ExerciseSessionRecord::class, range)
        for (s in sessions) {
            val id = s.metadata.id
            val mark = "${s.metadata.lastModifiedTime.toEpochMilli()}|${s.startTime.atZone(zone).toLocalDate()}"
            if (sentRecords.optString(id) == mark) continue
            val minutes = ((s.endTime.epochSecond - s.startTime.epochSecond) / 60).coerceIn(1, 24 * 60)
            val kcal = if (withCalories) {
                runCatching {
                    client.aggregate(
                        AggregateRequest(setOf(ActiveCaloriesBurnedRecord.ACTIVE_CALORIES_TOTAL), TimeRangeFilter.between(s.startTime, s.endTime)),
                    )[ActiveCaloriesBurnedRecord.ACTIVE_CALORIES_TOTAL]?.inKilocalories?.toLong()
                }.getOrNull()?.takeIf { it > 0 }
            } else null
            val (kind, label) = kindOf(s.exerciseType)
            val payload = JSONObject()
                .put("id", 0)
                .put("date", s.startTime.atZone(zone).toLocalDate().toString())
                .put("kind", kind)
                .put("minutes", minutes)
                .put("kcal", kcal ?: JSONObject.NULL)
                .put("note", s.title?.takeIf { it.isNotBlank() } ?: label)
                .put("hc_id", id)
            out.add("save_workout" to payload)
            newMarks[id] = mark
        }

        // Meals.
        val foods = readAll(client, NutritionRecord::class, range)
        for (n in foods) {
            val id = n.metadata.id
            val at = n.startTime.atZone(zone)
            val mark = "${n.metadata.lastModifiedTime.toEpochMilli()}|${at.toLocalDate()}"
            if (sentRecords.optString(id) == mark) continue
            val payload = JSONObject()
                .put("id", 0)
                .put("date", at.toLocalDate().toString())
                .put("slot", slotOf(n.mealType, at.toLocalTime()))
                .put("name", n.name?.takeIf { it.isNotBlank() } ?: "삼성헬스 기록")
                .put("kcal", (n.energy?.inKilocalories ?: 0.0).toLong().coerceIn(0, 20_000))
                .put("eaten", true)
                .put("hc_id", id)
            n.totalCarbohydrate?.inGrams?.let { payload.put("carbs", round1(it)) }
            n.protein?.inGrams?.let { payload.put("protein", round1(it)) }
            n.totalFat?.inGrams?.let { payload.put("fat", round1(it)) }
            out.add("save_meal" to payload)
            newMarks[id] = mark
        }

        // Steps: Health Connect's own daily total (it drops counts recorded twice by phone and watch).
        val sentSteps = sent(ctx, "sent_steps")
        val days = client.aggregateGroupByPeriod(
            AggregateGroupByPeriodRequest(
                metrics = setOf(StepsRecord.COUNT_TOTAL),
                timeRangeFilter = TimeRangeFilter.between(from.atStartOfDay(), today.atTime(LocalTime.MAX)),
                timeRangeSlicer = Period.ofDays(1),
            ),
        )
        var stepDays = 0
        val newSteps = HashMap<String, Long>()
        for (d in days) {
            val n = d.result[StepsRecord.COUNT_TOTAL] ?: continue
            stepDays++
            val day = d.startTime.toLocalDate().toString()
            if (sentSteps.optLong(day, -1) == n) continue
            out.add("set_steps" to JSONObject().put("date", day).put("steps", n))
            newSteps[day] = n
        }

        if (out.isNotEmpty() && !Sync.sendInbox(ctx, out)) {
            return fail(ctx, auto, "보내기 실패 · 연결 확인", sessions.size, foods.size, stepDays)
        }
        // Remember what went, and forget marks older than a month.
        val keepFrom = today.minusDays(31).toString()
        val marks = JSONObject()
        for (k in sentRecords.keys()) {
            val v = sentRecords.optString(k)
            if (v.substringAfter('|') >= keepFrom) marks.put(k, v)
        }
        for ((k, v) in newMarks) marks.put(k, v)
        val steps = JSONObject()
        for (k in sentSteps.keys()) if (k >= keepFrom) steps.put(k, sentSteps.optLong(k))
        for ((k, v) in newSteps) steps.put(k, v)
        prefs(ctx).edit().putString("sent_records", marks.toString()).putString("sent_steps", steps.toString()).apply()
        saveStatus(ctx, auto, sessions.size, foods.size, stepDays, out.size, null)
        return Result(true, if (out.isEmpty()) "새 기록 없음" else "${out.size}건 보냄")
    }

    /** For checking what Health Connect holds: each type's latest record date in the last year (null = none). */
    suspend fun latest(ctx: Context): List<Pair<String, String?>> {
        val client = HealthConnectClient.getOrCreate(ctx)
        val zone = ZoneId.systemDefault()
        val range = TimeRangeFilter.between(Instant.now().minusSeconds(366L * 86_400), Instant.now())
        suspend fun <T : androidx.health.connect.client.records.Record> last(type: KClass<T>, at: (T) -> Instant): String? =
            runCatching {
                client.readRecords(ReadRecordsRequest(type, range, ascendingOrder = false, pageSize = 1)).records.firstOrNull()
                    ?.let { at(it).atZone(zone).toLocalDate().toString() }
            }.getOrElse { "오류: ${it.javaClass.simpleName}" }
        return listOf(
            "운동" to last(ExerciseSessionRecord::class) { it.startTime },
            "식단" to last(NutritionRecord::class) { it.startTime },
            "걸음" to last(StepsRecord::class) { it.startTime },
        )
    }

    private fun fail(ctx: Context, auto: Boolean, msg: String, w: Int = 0, m: Int = 0, s: Int = 0): Result {
        saveStatus(ctx, auto, w, m, s, 0, msg)
        return Result(false, msg)
    }

    private suspend fun <T : androidx.health.connect.client.records.Record> readAll(
        client: HealthConnectClient, type: KClass<T>, range: TimeRangeFilter,
    ): List<T> {
        val all = ArrayList<T>()
        var token: String? = null
        do {
            val r = client.readRecords(ReadRecordsRequest(type, range, pageToken = token))
            all.addAll(r.records)
            token = r.pageToken
        } while (!token.isNullOrEmpty())
        return all
    }

    private fun round1(g: Double) = Math.round(g.coerceIn(0.0, 2000.0) * 10) / 10.0

    /** The meal it was logged as, or a guess from the time of day. */
    private fun slotOf(mealType: Int, time: LocalTime): String = when (mealType) {
        MealType.MEAL_TYPE_BREAKFAST -> "breakfast"
        MealType.MEAL_TYPE_LUNCH -> "lunch"
        MealType.MEAL_TYPE_DINNER -> "dinner"
        MealType.MEAL_TYPE_SNACK -> "snack"
        else -> when (time.hour) {
            in 4..10 -> "breakfast"
            in 11..15 -> "lunch"
            in 16..21 -> "dinner"
            else -> "snack"
        }
    }

    /** Holmes's exercise kind for a Health Connect exercise type, and a label for the note. */
    private fun kindOf(t: Int): Pair<String, String> = when (t) {
        ExerciseSessionRecord.EXERCISE_TYPE_WALKING -> "walking" to "걷기"
        ExerciseSessionRecord.EXERCISE_TYPE_RUNNING, ExerciseSessionRecord.EXERCISE_TYPE_RUNNING_TREADMILL -> "running" to "달리기"
        ExerciseSessionRecord.EXERCISE_TYPE_BIKING, ExerciseSessionRecord.EXERCISE_TYPE_BIKING_STATIONARY -> "cycling" to "자전거"
        ExerciseSessionRecord.EXERCISE_TYPE_SWIMMING_POOL, ExerciseSessionRecord.EXERCISE_TYPE_SWIMMING_OPEN_WATER -> "swimming" to "수영"
        ExerciseSessionRecord.EXERCISE_TYPE_STRENGTH_TRAINING, ExerciseSessionRecord.EXERCISE_TYPE_WEIGHTLIFTING,
        ExerciseSessionRecord.EXERCISE_TYPE_CALISTHENICS -> "strength" to "근력 운동"
        ExerciseSessionRecord.EXERCISE_TYPE_HIGH_INTENSITY_INTERVAL_TRAINING -> "hiit" to "인터벌"
        ExerciseSessionRecord.EXERCISE_TYPE_YOGA -> "yoga" to "요가"
        ExerciseSessionRecord.EXERCISE_TYPE_PILATES -> "pilates" to "필라테스"
        ExerciseSessionRecord.EXERCISE_TYPE_HIKING -> "hiking" to "등산"
        ExerciseSessionRecord.EXERCISE_TYPE_DANCING -> "dance" to "댄스"
        ExerciseSessionRecord.EXERCISE_TYPE_STRETCHING -> "stretching" to "스트레칭"
        ExerciseSessionRecord.EXERCISE_TYPE_ELLIPTICAL, ExerciseSessionRecord.EXERCISE_TYPE_STAIR_CLIMBING,
        ExerciseSessionRecord.EXERCISE_TYPE_ROWING_MACHINE -> "hiit" to "유산소"
        else -> "sports" to "운동"
    }
}
