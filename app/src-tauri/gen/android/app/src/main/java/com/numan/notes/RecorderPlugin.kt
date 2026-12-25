package com.numan.notes

import android.Manifest
import android.app.Activity
import android.content.ContentValues
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class SaveToDownloadsArgs {
    var name: String = ""
    var contents: String = ""
}

@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = "microphone"),
        Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "notifications")
    ]
)
class RecorderPlugin(private val activity: Activity) : Plugin(activity) {
    private fun hasMicPermission(): Boolean =
        ActivityCompat.checkSelfPermission(activity, Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED

    private fun hasNotificationPermission(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            ActivityCompat.checkSelfPermission(activity, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED

    @Command
    fun startForeground(invoke: Invoke) {
        if (!hasMicPermission()) {
            val aliases = if (hasNotificationPermission()) {
                arrayOf("microphone")
            } else {
                arrayOf("microphone", "notifications")
            }
            requestPermissionForAliases(aliases, invoke, "onMicrophonePermission")
            return
        }
        startServiceAndResolve(invoke)
    }

    @PermissionCallback
    fun onMicrophonePermission(invoke: Invoke) {
        if (!hasMicPermission()) {
            invoke.reject("Mikrofon izni verilmedi. Kayıt yapabilmek için uygulama izinlerinden mikrofonu aç.")
            return
        }
        startServiceAndResolve(invoke)
    }

    private fun startServiceAndResolve(invoke: Invoke) {
        try {
            val intent = Intent(activity, RecorderService::class.java)
            ContextCompat.startForegroundService(activity, intent)
            invoke.resolve(JSObject())
        } catch (e: Throwable) {
            invoke.reject("Kayıt servisi başlatılamadı: ${e.message ?: e.javaClass.simpleName}")
        }
    }

    @Command
    fun stopForeground(invoke: Invoke) {
        try {
            activity.stopService(Intent(activity, RecorderService::class.java))
            invoke.resolve(JSObject())
        } catch (e: Throwable) {
            invoke.reject("Kayıt servisi durdurulamadı: ${e.message ?: e.javaClass.simpleName}")
        }
    }

    @Command
    fun saveToDownloads(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(SaveToDownloadsArgs::class.java)
            val name = args.name
            val bytes = args.contents.toByteArray(Charsets.UTF_8)
            val mime = when {
                name.endsWith(".ics") -> "text/calendar"
                name.endsWith(".json") -> "application/json"
                else -> "application/octet-stream"
            }

            val savedPath = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val resolver = activity.contentResolver
                val values = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, name)
                    put(MediaStore.Downloads.MIME_TYPE, mime)
                    put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                    ?: throw IllegalStateException("Download klasöründe dosya oluşturulamadı")
                try {
                    resolver.openOutputStream(uri)?.use { it.write(bytes) }
                        ?: throw IllegalStateException("Download dosyası yazılamadı")
                    val done = ContentValues().apply {
                        put(MediaStore.Downloads.IS_PENDING, 0)
                    }
                    resolver.update(uri, done, null, null)
                } catch (e: Throwable) {
                    resolver.delete(uri, null, null)
                    throw e
                }
                var actualName = name
                resolver.query(uri, arrayOf(MediaStore.Downloads.DISPLAY_NAME), null, null, null)?.use { c ->
                    if (c.moveToFirst()) {
                        actualName = c.getString(0) ?: name
                    }
                }
                "${Environment.DIRECTORY_DOWNLOADS}/$actualName"
            } else {
                @Suppress("DEPRECATION")
                val dir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
                dir.mkdirs()
                val file = File(dir, name)
                file.writeBytes(bytes)
                file.absolutePath
            }

            invoke.resolve(JSObject().put("path", savedPath))
        } catch (e: Throwable) {
            invoke.reject("Download klasörüne kaydedilemedi: ${e.message ?: e.javaClass.simpleName}")
        }
    }
}
