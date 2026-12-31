package io.github.tugayiltus.proteodesk

import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.io.File

private const val LOG_TAG = "UpdateInstaller"
private const val EXTRA_NOTE = "note"

/**
 * Hands a package that the check of updates accepted to Android. Android compares its signature with the installed app
 * and asks the user. [note] is the file that the next check reads.
 */
fun installUpdate(context: Context, apk: File, note: File) {
    try {
        val installer = context.packageManager.packageInstaller
        // Of earlier questions that the user did not answer.
        installer.mySessions.forEach { installer.abandonSession(it.sessionId) }
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(context.packageName)
        params.setSize(apk.length())
        val id = installer.createSession(params)
        installer.openSession(id).use { session ->
            session.openWrite(apk.name, 0, apk.length()).use { output ->
                apk.inputStream().use { it.copyTo(output) }
                session.fsync(output)
            }
            val result = Intent(context, UpdateReceiver::class.java).putExtra(EXTRA_NOTE, note.path)
            // Android adds the status to this intent.
            val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
            val pending = PendingIntent.getBroadcast(context, id, result, PendingIntent.FLAG_UPDATE_CURRENT or mutable)
            session.commit(pending.intentSender)
        }
    } catch (e: Exception) {
        // An exception must not reach the native caller.
        Log.e(LOG_TAG, "The update cannot be handed to Android", e)
        writeError(note, e.toString())
    }
}

private fun writeError(note: File, error: String) {
    try {
        note.writeText(JSONObject(note.readText()).put("error", error).toString())
    } catch (e: Exception) {
        Log.e(LOG_TAG, "The result of the update cannot be written", e)
    }
}

class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val note = File(intent.getStringExtra(EXTRA_NOTE) ?: return)
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> askUser(context, intent, note)
            PackageInstaller.STATUS_SUCCESS -> Log.i(LOG_TAG, "The update is installed")
            PackageInstaller.STATUS_FAILURE_ABORTED -> Log.i(LOG_TAG, "The user did not agree to the update")
            else -> {
                val reason = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
                Log.e(LOG_TAG, "The update was not installed: $reason")
                writeError(note, reason ?: "Android did not install the package")
            }
        }
    }

    /** An app in the background may not open a window, so the question of Android opens from a notification. */
    private fun askUser(context: Context, intent: Intent, note: File) {
        @Suppress("DEPRECATION")
        val question = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
        question.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val open = PendingIntent.getActivity(
            context, 0, question, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val version = JSONObject(note.readText()).getString("version")
        val notification = NotificationCompat.Builder(context, NOTIFY_CHANNEL_ID)
            .setSmallIcon(R.mipmap.ic_stat_logo)
            .setContentTitle(translate("Update"))
            .setContentText("ProteoDesk $version")
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        manager.notify(UPDATE_NOTIFY_ID, notification)
    }
}
