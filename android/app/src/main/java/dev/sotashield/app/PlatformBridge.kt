package dev.sotashield.app

import android.Manifest
import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.telephony.CellInfo
import android.telephony.CellInfoCdma
import android.telephony.CellInfoGsm
import android.telephony.CellInfoLte
import android.telephony.CellInfoNr
import android.telephony.CellInfoWcdma
import android.telephony.CellIdentityNr
import android.telephony.CellSignalStrengthNr
import android.telephony.TelephonyManager
import android.location.Location
import android.location.LocationManager
import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject

/**
 * Thin Kotlin bridge for the Rust core.
 *
 * The Rust side pulls data from this class through JNI (see `sota-platform`).
 * Everything here is passive: telephony and location are only read, never
 * modified, and no traffic is intercepted.
 */
object PlatformBridge {

    private const val CHANNEL_ID = "sota_shield_alerts"
    private const val CHANNEL_NAME = "Sota Shield alerts"

    @JvmStatic
    fun snapshot(context: Context): String {
        val app = context.applicationContext
        val snapshot = JSONObject()
        val now = System.currentTimeMillis()
        snapshot.put("tsMs", now)
        snapshot.put("elapsedMs", SystemClock.elapsedRealtime())

        val cells = JSONArray()
        val errors = JSONArray()
        try {
            val telephony = app.getSystemService(Context.TELEPHONY_SERVICE) as TelephonyManager
            val all = telephony.allCellInfo ?: emptyList()
            for (info in all) {
                val cell = toJson(info)
                if (cell != null) cells.put(cell)
            }
        } catch (error: Throwable) {
            errors.put("telephony: ${error.message ?: error::class.java.simpleName}")
        }
        snapshot.put("cells", cells)

        val location = lastKnownLocation(app)
        if (location != null) {
            val loc = JSONObject()
            loc.put("lat", location.latitude)
            loc.put("lon", location.longitude)
            loc.put("accuracy", location.accuracy)
            loc.put("altitude", if (location.hasAltitude()) location.altitude else JSONObject.NULL)
            loc.put("speed", if (location.hasSpeed()) location.speed else JSONObject.NULL)
            loc.put("bearing", if (location.hasBearing()) location.bearing else JSONObject.NULL)
            loc.put("provider", location.provider ?: "unknown")
            loc.put("mock", isMockLocation(location))
            loc.put("ageMs", (now - location.time).coerceAtLeast(0))
            snapshot.put("location", loc)
        } else {
            snapshot.put("location", JSONObject.NULL)
        }

        snapshot.put("sim", simJson(app))
        snapshot.put("network", networkJson(app))
        snapshot.put("permission", JSONObject(permissions(app)))
        snapshot.put("neighborReporting", hasPermission(app, Manifest.permission.ACCESS_FINE_LOCATION))
        snapshot.put("errors", errors)
        return snapshot.toString()
    }

    @JvmStatic
    fun permissions(context: Context): String {
        val app = context.applicationContext
        val location = hasPermission(app, Manifest.permission.ACCESS_FINE_LOCATION) ||
            hasPermission(app, Manifest.permission.ACCESS_COARSE_LOCATION)
        val background = hasPermission(app, Manifest.permission.ACCESS_BACKGROUND_LOCATION)
        val notifications = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            hasPermission(app, Manifest.permission.POST_NOTIFICATIONS)
        } else {
            true
        }
        val json = JSONObject()
        json.put("locationFine", location)
        json.put("locationBackground", background)
        json.put("postNotifications", notifications)
        json.put("foregroundService", true)
        json.put("allGranted", location && background)
        return json.toString()
    }

    @JvmStatic
    fun notify(context: Context, title: String, body: String, id: Int) {
        val app = context.applicationContext
        ensureChannel(app)
        val manager = app.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val notification = android.app.Notification.Builder(app, CHANNEL_ID)
            .setContentTitle(title)
            .setContentText(body)
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setAutoCancel(true)
            .build()
        try {
            manager.notify(id, notification)
        } catch (_: SecurityException) {
            // POST_NOTIFICATIONS not granted: the UI shows the state instead.
        }
    }

    @JvmStatic
    fun getSecret(context: Context, key: String): String? = SecureStore.get(context, key)

    @JvmStatic
    fun setSecret(context: Context, key: String, value: String) {
        SecureStore.put(context, key, value)
    }

    @JvmStatic
    fun deleteSecret(context: Context, key: String) {
        SecureStore.delete(context, key)
    }

    @JvmStatic
    fun shareText(context: Context, text: String) {
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, text)
        }
        val chooser = Intent.createChooser(intent, "Sota Shield")
        if (context is Activity) {
            context.startActivity(chooser)
        } else {
            chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.applicationContext.startActivity(chooser)
        }
    }

    @JvmStatic
    fun locale(context: Context): String {
        val locale = context.applicationContext.resources.configuration.locales[0]
        return if (locale.language == "en") "en" else "ru"
    }

    @JvmStatic
    fun batteryLow(context: Context): Boolean {
        val manager = context.applicationContext.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
            ?: return false
        val level = manager.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
        return level in 1..15
    }

    @JvmStatic
    fun dataDir(context: Context): String = context.applicationContext.filesDir.absolutePath

    private fun ensureChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (manager.getNotificationChannel(CHANNEL_ID) == null) {
            val channel = NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_HIGH)
            channel.description = "High cellular anomaly estimates"
            manager.createNotificationChannel(channel)
        }
    }

    private fun hasPermission(context: Context, permission: String): Boolean =
        context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    private fun isMockLocation(location: Location): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            location.isMock
        } else {
            false
        }
    }

    private fun lastKnownLocation(context: Context): Location? {
        val manager = context.getSystemService(Context.LOCATION_SERVICE) as? LocationManager ?: return null
        val providers = manager.getProviders(true)
        var best: Location? = null
        for (provider in providers) {
            val candidate = try {
                @Suppress("MissingPermission")
                manager.getLastKnownLocation(provider)
            } catch (_: SecurityException) {
                null
            }
            if (candidate != null && (best == null || candidate.time > best!!.time)) {
                best = candidate
            }
        }
        return best
    }

    private fun simJson(context: Context): JSONObject {
        val json = JSONObject()
        val telephony = context.applicationContext.getSystemService(Context.TELEPHONY_SERVICE) as? TelephonyManager
        try {
            val subscription = telephony
            json.put("mcc", subscription?.networkOperator?.take(3)?.ifEmpty { null } ?: JSONObject.NULL)
            json.put("mnc", subscription?.networkOperator?.drop(3)?.takeIf { it.isNotEmpty() } ?: JSONObject.NULL)
            json.put("roaming", subscription?.isNetworkRoaming ?: JSONObject.NULL)
            json.put("operatorName", subscription?.networkOperatorName ?: JSONObject.NULL)
        } catch (_: Throwable) {
            json.put("mcc", JSONObject.NULL)
            json.put("mnc", JSONObject.NULL)
            json.put("roaming", JSONObject.NULL)
            json.put("operatorName", JSONObject.NULL)
        }
        return json
    }

    private fun networkJson(context: Context): JSONObject {
        val json = JSONObject()
        val telephony = context.applicationContext.getSystemService(Context.TELEPHONY_SERVICE) as? TelephonyManager
        val service = telephony?.serviceState
        json.put("rat", telephony?.dataNetworkType?.let { ratName(it) } ?: "UNKNOWN")
        json.put("serviceState", service?.let { serviceStateName(it) } ?: "UNKNOWN")
        json.put("dataState", dataState(context))
        json.put("display5g", telephony?.dataNetworkType == android.telephony.TelephonyManager.NETWORK_TYPE_NR)
        json.put("operatorNumeric", telephony?.networkOperator ?: JSONObject.NULL)
        return json
    }

    private fun dataState(context: Context): String {
        val manager = context.applicationContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            ?: return "UNKNOWN"
        val network = manager.activeNetwork ?: return "DISCONNECTED"
        val capabilities = manager.getNetworkCapabilities(network) ?: return "DISCONNECTED"
        return if (capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) {
            "CONNECTED"
        } else {
            "DISCONNECTED"
        }
    }

    private fun ratName(networkType: Int): String = when (networkType) {
        TelephonyManager.NETWORK_TYPE_GPRS, TelephonyManager.NETWORK_TYPE_EDGE, TelephonyManager.NETWORK_TYPE_GSM -> "GSM"
        TelephonyManager.NETWORK_TYPE_UMTS, TelephonyManager.NETWORK_TYPE_HSDPA, TelephonyManager.NETWORK_TYPE_HSUPA,
        TelephonyManager.NETWORK_TYPE_HSPA, TelephonyManager.NETWORK_TYPE_HSPAP, TelephonyManager.NETWORK_TYPE_CDMA,
        TelephonyManager.NETWORK_TYPE_EVDO_0, TelephonyManager.NETWORK_TYPE_EVDO_A -> "WCDMA"
        TelephonyManager.NETWORK_TYPE_LTE -> "LTE"
        TelephonyManager.NETWORK_TYPE_NR -> "NR"
        else -> "UNKNOWN"
    }

    private fun serviceStateName(state: android.telephony.ServiceState): String = when (state.state) {
        android.telephony.ServiceState.STATE_IN_SERVICE -> "IN_SERVICE"
        android.telephony.ServiceState.STATE_OUT_OF_SERVICE -> "OUT_OF_SERVICE"
        android.telephony.ServiceState.STATE_EMERGENCY_ONLY -> "EMERGENCY"
        else -> "UNKNOWN"
    }

    private fun toJson(info: CellInfo): JSONObject? {
        val json = JSONObject()
        when (info) {
            is CellInfoLte -> {
                val identity = info.cellIdentity
                val signal = info.cellSignalStrength
                json.put("rat", "LTE")
                json.put("registered", info.isRegistered)
                json.put("mcc", identity.mccString ?: JSONObject.NULL)
                json.put("mnc", identity.mncString ?: JSONObject.NULL)
                json.put("tac", identity.tac)
                json.put("ci", identity.ci)
                json.put("pci", identity.pci)
                json.put("arfcn", identity.earfcn)
                json.put(
                    "band",
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                        identity.bands.firstOrNull() ?: JSONObject.NULL
                    } else {
                        JSONObject.NULL
                    }
                )
                json.put("rsrp", signal.rsrp)
                json.put("rsrq", signal.rsrq)
                json.put("rssi", signal.rssi)
                json.put("sinr", signal.rssnr.toDouble())
                json.put("ta", signal.timingAdvance)
                json.put("level", signal.level)
            }
            is CellInfoNr -> {
                val identity = info.cellIdentity as? CellIdentityNr
                val signal = info.cellSignalStrength as? CellSignalStrengthNr
                json.put("rat", "NR")
                json.put("registered", info.isRegistered)
                json.put("mcc", identity?.mccString ?: JSONObject.NULL)
                json.put("mnc", identity?.mncString ?: JSONObject.NULL)
                json.put("tac", identity?.tac ?: JSONObject.NULL)
                json.put("ci", identity?.nci ?: JSONObject.NULL)
                json.put("pci", identity?.pci ?: JSONObject.NULL)
                json.put("arfcn", identity?.nrarfcn ?: JSONObject.NULL)
                json.put(
                    "band",
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                        identity?.bands?.firstOrNull() ?: JSONObject.NULL
                    } else {
                        JSONObject.NULL
                    }
                )
                json.put("rsrp", signal?.ssRsrp ?: JSONObject.NULL)
                json.put("rsrq", signal?.ssRsrq ?: JSONObject.NULL)
                json.put("rssi", JSONObject.NULL)
                json.put("sinr", signal?.ssSinr?.toDouble() ?: JSONObject.NULL)
                json.put("ta", JSONObject.NULL)
                json.put("level", signal?.level ?: JSONObject.NULL)
            }
            is CellInfoGsm -> {
                val identity = info.cellIdentity
                val signal = info.cellSignalStrength
                json.put("rat", "GSM")
                json.put("registered", info.isRegistered)
                json.put("mcc", identity.mccString ?: JSONObject.NULL)
                json.put("mnc", identity.mncString ?: JSONObject.NULL)
                json.put("tac", identity.lac)
                json.put("ci", identity.cid)
                json.put("pci", JSONObject.NULL)
                json.put("arfcn", identity.arfcn)
                json.put("band", JSONObject.NULL)
                json.put("rsrp", JSONObject.NULL)
                json.put("rsrq", JSONObject.NULL)
                json.put("rssi", signal.rssi)
                json.put("sinr", JSONObject.NULL)
                json.put("ta", JSONObject.NULL)
                json.put("level", signal.level)
            }
            is CellInfoWcdma -> {
                val identity = info.cellIdentity
                val signal = info.cellSignalStrength
                json.put("rat", "WCDMA")
                json.put("registered", info.isRegistered)
                json.put("mcc", identity.mccString ?: JSONObject.NULL)
                json.put("mnc", identity.mncString ?: JSONObject.NULL)
                json.put("tac", identity.lac)
                json.put("ci", identity.cid)
                json.put("pci", identity.psc)
                json.put("arfcn", identity.uarfcn)
                json.put("band", JSONObject.NULL)
                json.put("rsrp", JSONObject.NULL)
                json.put("rsrq", JSONObject.NULL)
                json.put("rssi", signal.dbm)
                json.put("sinr", JSONObject.NULL)
                json.put("ta", JSONObject.NULL)
                json.put("level", signal.level)
            }
            is CellInfoCdma -> {
                val identity = info.cellIdentity
                val signal = info.cellSignalStrength
                json.put("rat", "CDMA")
                json.put("registered", info.isRegistered)
                json.put("mcc", JSONObject.NULL)
                json.put("mnc", JSONObject.NULL)
                json.put("tac", JSONObject.NULL)
                json.put("ci", identity.basestationId)
                json.put("pci", JSONObject.NULL)
                json.put("arfcn", JSONObject.NULL)
                json.put("band", JSONObject.NULL)
                json.put("rsrp", JSONObject.NULL)
                json.put("rsrq", JSONObject.NULL)
                json.put("rssi", signal.cdmaDbm)
                json.put("sinr", JSONObject.NULL)
                json.put("ta", JSONObject.NULL)
                json.put("level", signal.level)
            }
            else -> return null
        }
        return json
    }
}
