package com.johnny.holmes

import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.health.connect.client.HealthConnectClient
import androidx.health.connect.client.HealthConnectFeatures
import androidx.health.connect.client.PermissionController
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * The Samsung Health sync screen: Health Connect and permission state, the last sync (time and
 * how many records it found, since Samsung Health → Health Connect can miss things), a sync
 * button. Also what Health Connect opens when it asks why Holmes wants the data.
 */
class HealthSyncActivity : ComponentActivity() {
    private lateinit var state: TextView
    private lateinit var last: TextView
    private lateinit var perm: Button
    private lateinit var sync: Button
    private var busy = false

    private val ask = registerForActivityResult(
        PermissionController.createRequestPermissionResultContract(),
    ) { refresh() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pad = dp(20)
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, dp(28), pad, pad)
        }
        col.addView(text("삼성헬스 연동", 22f, bold = true))
        col.addView(rule())
        col.addView(text("운동 · 식단 · 걸음 수 → Holmes", 14f, muted = true))
        state = text("", 15f).also { it.setPadding(0, dp(16), 0, 0); col.addView(it) }
        last = text("", 15f).also { it.setPadding(0, dp(14), 0, 0); col.addView(it) }
        perm = button("권한 허용") { askPermissions() }.also { col.addView(it) }
        sync = button("지금 동기화") { syncNow() }.also { col.addView(it) }
        col.addView(button("Health Connect 열기") { openHealthConnect() })
        col.addView(text(
            "삼성헬스 → 설정 → Health Connect에서 운동·영양·걸음 수 공유 켜기 필요\n" +
                "앱이 닫혀 있을 때는 몇 시간마다 자동 동기화 (백그라운드 읽기 허용 시)\n" +
                "최근 14일 다시 확인 · 같은 기록은 한 번만",
            12.5f, muted = true,
        ).also { it.setPadding(0, dp(20), 0, 0) })
        val scroll = ScrollView(this).apply { setBackgroundColor(getColor(R.color.page_bg)); addView(col) }
        setContentView(scroll)
        scroll.setOnApplyWindowInsetsListener { v, insets ->
            @Suppress("DEPRECATION")
            v.setPadding(0, insets.systemWindowInsetTop, 0, insets.systemWindowInsetBottom)
            insets
        }
        HealthWorker.schedule(applicationContext)
    }

    override fun onResume() {
        super.onResume()
        refresh()
    }

    private fun refresh() {
        lifecycleScope.launch {
            val ctx = applicationContext
            val lines = ArrayList<String>()
            val status = HealthConnectClient.getSdkStatus(ctx)
            var need = HealthSync.PERMISSIONS
            when (status) {
                HealthConnectClient.SDK_AVAILABLE -> {
                    val client = HealthConnectClient.getOrCreate(ctx)
                    val bg = client.features.getFeatureStatus(HealthConnectFeatures.FEATURE_READ_HEALTH_DATA_IN_BACKGROUND) ==
                        HealthConnectFeatures.FEATURE_STATUS_AVAILABLE
                    if (bg) need = need + HealthSync.BACKGROUND
                    val have = client.permissionController.getGrantedPermissions()
                    val missing = need - have
                    lines += "Health Connect · 사용 가능"
                    lines += "권한 · " + when {
                        (HealthSync.PERMISSIONS - have).isEmpty() -> "허용됨"
                        have.intersect(HealthSync.PERMISSIONS).isEmpty() -> "없음"
                        else -> "일부만 허용"
                    }
                    lines += "백그라운드 읽기 · " + when {
                        !bg -> "이 기기 미지원 (앱 열 때·버튼으로 동기화)"
                        have.contains(HealthSync.BACKGROUND) -> "허용됨"
                        else -> "미허용"
                    }
                    if ((HealthSync.PERMISSIONS - have).isEmpty()) {
                        lines += "Health Connect 안 최근 기록 · " + HealthSync.latest(ctx).joinToString(" · ") { (k, v) -> "$k ${v?.substring(5)?.replace('-', '/') ?: "없음"}" }
                    }
                    perm.visibility = if (missing.isEmpty()) View.GONE else View.VISIBLE
                    sync.isEnabled = !busy
                }
                HealthConnectClient.SDK_UNAVAILABLE_PROVIDER_UPDATE_REQUIRED -> {
                    lines += "Health Connect · 업데이트 필요"
                    perm.visibility = View.GONE
                    sync.isEnabled = false
                }
                else -> {
                    lines += "Health Connect · 없음"
                    perm.visibility = View.GONE
                    sync.isEnabled = false
                }
            }
            if (!Store.hasSession(ctx)) lines += "Holmes 로그인 필요 (앱에서 로그인)"
            state.text = lines.joinToString("\n")
            perm.tag = need

            val s = HealthSync.status(ctx)
            last.text = if (s == null) {
                "마지막 동기화 · 없음"
            } else {
                val at = SimpleDateFormat("M월 d일 HH:mm", Locale.KOREA).format(Date(s.at))
                buildString {
                    append("마지막 동기화 · $at ${if (s.auto) "(자동)" else "(수동)"}\n")
                    append("가져온 기록 · 운동 ${s.workouts} · 식단 ${s.meals} · 걸음 ${s.stepDays}일\n")
                    append("보낸 변경 · ${s.sent}건")
                    if (s.error != null) append("\n오류 · ${s.error}")
                }
            }
        }
    }

    @Suppress("UNCHECKED_CAST")
    private fun askPermissions() {
        val need = (perm.tag as? Set<String>) ?: HealthSync.PERMISSIONS
        ask.launch(need)
    }

    private fun syncNow() {
        if (busy) return
        busy = true
        sync.isEnabled = false
        sync.text = "동기화 중…"
        lifecycleScope.launch {
            val r = runCatching { HealthSync.run(applicationContext, auto = false) }
                .getOrElse { HealthSync.Result(false, it.message ?: "오류") }
            busy = false
            sync.text = "지금 동기화"
            android.widget.Toast.makeText(this@HealthSyncActivity, r.message, android.widget.Toast.LENGTH_SHORT).show()
            refresh()
        }
    }

    private fun openHealthConnect() {
        val intents = listOf(
            Intent("android.health.connect.action.HEALTH_HOME_SETTINGS"),
            Intent("androidx.health.ACTION_HEALTH_CONNECT_SETTINGS"),
            Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=com.google.android.apps.healthdata")),
        )
        for (i in intents) if (runCatching { startActivity(i) }.isSuccess) return
    }

    // ---- small view helpers (no layout files)

    private fun dp(v: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    private fun text(s: String, size: Float, bold: Boolean = false, muted: Boolean = false) = TextView(this).apply {
        text = s
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
        setTextColor(getColor(if (muted) R.color.w_muted else R.color.w_text))
        if (bold) typeface = Typeface.DEFAULT_BOLD
        setLineSpacing(0f, 1.35f)
    }

    private fun rule() = View(this).apply {
        setBackgroundColor(getColor(R.color.w_text))
        layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(1)).apply { setMargins(0, dp(10), 0, dp(10)) }
    }

    private fun button(label: String, onClick: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
        setTextColor(getColor(R.color.w_on_today))
        setBackgroundColor(getColor(R.color.w_today_bg))
        gravity = Gravity.CENTER
        stateListAnimator = null
        layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(50)).apply { setMargins(0, dp(14), 0, 0) }
        setOnClickListener { onClick() }
    }
}
