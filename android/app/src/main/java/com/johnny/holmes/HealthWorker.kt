package com.johnny.holmes

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

/** Samsung Health sync in the background: every few hours, and once when the app opens. */
class HealthWorker(ctx: Context, params: WorkerParameters) : CoroutineWorker(ctx, params) {
    override suspend fun doWork(): Result {
        // Nothing to do until the sync screen was set up (permissions asked once).
        if (!HealthSync.available(applicationContext) || HealthSync.granted(applicationContext).isEmpty()) return Result.success()
        val r = runCatching { HealthSync.run(applicationContext, auto = true) }.getOrNull()
        return if (r == null || (!r.ok && r.message.startsWith("보내기"))) Result.retry() else Result.success()
    }

    companion object {
        private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

        fun schedule(ctx: Context) {
            val wm = WorkManager.getInstance(ctx)
            wm.enqueueUniquePeriodicWork(
                "health-sync",
                ExistingPeriodicWorkPolicy.KEEP,
                PeriodicWorkRequestBuilder<HealthWorker>(4, TimeUnit.HOURS).setConstraints(online).build(),
            )
            wm.enqueueUniqueWork(
                "health-sync-open",
                ExistingWorkPolicy.KEEP,
                OneTimeWorkRequestBuilder<HealthWorker>().setConstraints(online).build(),
            )
        }
    }
}
