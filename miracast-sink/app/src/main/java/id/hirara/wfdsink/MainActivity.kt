package id.hirara.wfdsink

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Typeface
import android.net.NetworkInfo
import android.net.wifi.p2p.WifiP2pDevice
import android.net.wifi.p2p.WifiP2pManager
import android.net.wifi.p2p.WifiP2pWfdInfo
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.provider.Settings
import android.util.Log
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Prototype gerbang 1+2 riset Miracast sink — penerima Miracast/WFD umum, tanpa
 * asumsi merk/model perangkat tertentu (baik sisi sink maupun sisi sumber):
 *  - Gerbang 1 (discovery): iklankan perangkat ini sebagai WFD PRIMARY_SINK lewat API
 *    publik WifiP2pWfdInfo + discoverPeers. Lolos bila nama perangkat ini muncul di
 *    pemilih wireless display perangkat sumber (target tes pertama: Wireless DeX
 *    Samsung, tapi sumbernya boleh merk apa pun).
 *  - Gerbang 2 (negosiasi): ServerSocket RTSP di port 7236 yang HANYA mencatat bytes
 *    mentah yang masuk. Prototype ini sengaja TIDAK membalas protokol apa pun —
 *    balasan M1-M7 dirancang di fase berikutnya berdasarkan log yang terkumpul.
 *
 * Semua kejadian penting ditulis ke logcat (tag WfdSink) dan ke log di layar.
 */
@SuppressLint("MissingPermission") // izin dicek manual di missingPermissions() sebelum discovery
class MainActivity : Activity() {

    companion object {
        private const val TAG = "WfdSink"
        private const val RTSP_PORT = 7236
        private const val REQ_PERMS = 1001
        private const val MAX_LOG_LINES = 300
    }

    private lateinit var manager: WifiP2pManager
    private lateinit var channel: WifiP2pManager.Channel
    private lateinit var statusView: TextView
    private lateinit var logView: TextView
    private lateinit var scrollView: ScrollView
    private lateinit var startButton: Button
    private lateinit var stopButton: Button

    private val logLines = ArrayDeque<String>()
    private val rtspListener = RtspListener(RTSP_PORT) { msg -> log(msg) }

    @Volatile
    private var running = false
    private var ownDeviceName: String? = null

    private val p2pReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION -> {
                    val state = intent.getIntExtra(WifiP2pManager.EXTRA_WIFI_STATE, -1)
                    log(
                        "P2P state: " + if (state == WifiP2pManager.WIFI_P2P_STATE_ENABLED) {
                            "ENABLED"
                        } else {
                            "DISABLED (code=$state)"
                        }
                    )
                }

                WifiP2pManager.WIFI_P2P_PEERS_CHANGED_ACTION -> {
                    log("Peers changed — meminta daftar peer…")
                    requestPeers()
                }

                WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION -> {
                    @Suppress("DEPRECATION")
                    val ni = intent.getParcelableExtra<NetworkInfo>(WifiP2pManager.EXTRA_NETWORK_INFO)
                    if (ni != null && ni.isConnected) {
                        log("Connection changed: TERHUBUNG — meminta info koneksi…")
                        requestConnectionInfo()
                    } else {
                        log("Connection changed: tidak terhubung / putus")
                    }
                }

                WifiP2pManager.WIFI_P2P_THIS_DEVICE_CHANGED_ACTION -> {
                    @Suppress("DEPRECATION")
                    val dev = intent.getParcelableExtra<WifiP2pDevice>(WifiP2pManager.EXTRA_WIFI_P2P_DEVICE)
                    if (dev != null) {
                        ownDeviceName = dev.deviceName
                        log("Perangkat ini: '${dev.deviceName}' (${dev.deviceAddress}), status=${deviceStatus(dev.status)}")
                        refreshStatus()
                    }
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        buildUi()

        manager = getSystemService(Context.WIFI_P2P_SERVICE) as WifiP2pManager
        channel = manager.initialize(this, Looper.getMainLooper()) {
            log("Channel P2P terputus (onChannelDisconnected)")
        }
        registerP2pReceiver()

        log("Miracast Receiver (Proto) siap. Android API ${Build.VERSION.SDK_INT}, perangkat: ${Build.MANUFACTURER} ${Build.MODEL}")
        log("Tekan Start, lalu buka pemilih wireless display di perangkat sumber dan cari nama perangkat ini.")
        refreshStatus()
    }

    override fun onDestroy() {
        try {
            unregisterReceiver(p2pReceiver)
        } catch (_: Exception) {
        }
        rtspListener.stop()
        super.onDestroy()
    }

    private fun registerP2pReceiver() {
        val filter = IntentFilter().apply {
            addAction(WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION)
            addAction(WifiP2pManager.WIFI_P2P_PEERS_CHANGED_ACTION)
            addAction(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION)
            addAction(WifiP2pManager.WIFI_P2P_THIS_DEVICE_CHANGED_ACTION)
        }
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(p2pReceiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(p2pReceiver, filter)
        }
        log("BroadcastReceiver P2P terdaftar (state/peers/connection/this-device)")
    }

    // ---------------------------------------------------------------- UI

    private fun buildUi() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(32, 32, 32, 32)
        }
        statusView = TextView(this).apply {
            textSize = 18f
            typeface = Typeface.DEFAULT_BOLD
            text = "Berhenti"
        }
        root.addView(statusView)

        val buttonRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, 24, 0, 24)
        }
        startButton = Button(this).apply {
            text = "Start"
            setOnClickListener { onStartClicked() }
        }
        stopButton = Button(this).apply {
            text = "Stop"
            setOnClickListener { stopSink() }
        }
        buttonRow.addView(startButton, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        buttonRow.addView(stopButton, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        root.addView(buttonRow)

        logView = TextView(this).apply {
            textSize = 11f
            typeface = Typeface.MONOSPACE
        }
        scrollView = ScrollView(this).apply { addView(logView) }
        root.addView(scrollView, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))

        setContentView(root)
        updateButtons()
    }

    private fun updateButtons() {
        startButton.isEnabled = !running
        stopButton.isEnabled = running
    }

    private fun refreshStatus() {
        val name = ownDeviceName ?: "(nama belum diketahui)"
        setStatus(
            if (running) {
                "AKTIF sebagai WFD sink — nama P2P: $name — menunggu perangkat sumber…"
            } else {
                "Berhenti — nama P2P perangkat: $name"
            }
        )
    }

    private fun setStatus(text: String) {
        runOnUiThread { statusView.text = text }
    }

    private fun log(msg: String) {
        Log.i(TAG, msg)
        val stamp = SimpleDateFormat("HH:mm:ss.SSS", Locale.US).format(Date())
        synchronized(logLines) {
            logLines.addLast("[$stamp] $msg")
            while (logLines.size > MAX_LOG_LINES) logLines.removeFirst()
        }
        runOnUiThread {
            logView.text = synchronized(logLines) { logLines.joinToString("\n") }
            scrollView.post { scrollView.fullScroll(View.FOCUS_DOWN) }
        }
    }

    // ---------------------------------------------------------------- izin

    private fun missingPermissions(): List<String> {
        val need = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= 33) {
            if (checkSelfPermission(Manifest.permission.NEARBY_WIFI_DEVICES) != PackageManager.PERMISSION_GRANTED) {
                need += Manifest.permission.NEARBY_WIFI_DEVICES
            }
        } else {
            if (checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
                need += Manifest.permission.ACCESS_FINE_LOCATION
            }
        }
        return need
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != REQ_PERMS) return
        for (i in permissions.indices) {
            val granted = grantResults.getOrNull(i) == PackageManager.PERMISSION_GRANTED
            log("Izin ${permissions[i]}: ${if (granted) "DIBERIKAN" else "DITOLAK"}")
        }
        // Tetap lanjut startSink: kegagalan karena izin akan terlihat jelas di log discovery.
        startSink()
    }

    // ---------------------------------------------------------------- start/stop

    private fun onStartClicked() {
        if (running) return
        val missing = missingPermissions()
        if (missing.isNotEmpty()) {
            log("Meminta izin dulu: ${missing.joinToString()}")
            requestPermissions(missing.toTypedArray(), REQ_PERMS)
            return
        }
        startSink()
    }

    private fun startSink() {
        if (running) return
        running = true
        updateButtons()
        log("=== START: mengiklankan WFD sink ===")
        trySetDeviceName(resolveAdvertisedName())
        applyWfdInfo(sessionAvailable = true)
        rtspListener.start()
        manager.discoverPeers(channel, actionListener("discoverPeers"))
        log("Discovery berjalan. Buka pemilih wireless display di perangkat sumber sekarang — cari nama perangkat ini di daftar display.")
        refreshStatus()
    }

    private fun stopSink() {
        if (!running) return
        running = false
        updateButtons()
        log("=== STOP ===")
        manager.stopPeerDiscovery(channel, actionListener("stopPeerDiscovery"))
        rtspListener.stop()
        applyWfdInfo(sessionAvailable = false)
        refreshStatus()
    }

    // ---------------------------------------------------------------- WFD

    private fun applyWfdInfo(sessionAvailable: Boolean) {
        val info = WifiP2pWfdInfo()
        info.isEnabled = true
        info.deviceType = WifiP2pWfdInfo.DEVICE_TYPE_PRIMARY_SINK
        info.isSessionAvailable = sessionAvailable
        info.setControlPort(RTSP_PORT)
        info.setMaxThroughput(50)
        try {
            manager.setWfdInfo(channel, info, object : WifiP2pManager.ActionListener {
                override fun onSuccess() {
                    log("setWfdInfo OK: PRIMARY_SINK, sessionAvailable=$sessionAvailable, controlPort=$RTSP_PORT")
                }

                override fun onFailure(reason: Int) {
                    log("setWfdInfo GAGAL: reason=${reasonName(reason)}")
                }
            })
        } catch (t: Throwable) {
            log(
                "setWfdInfo melempar ${t.javaClass.simpleName}: ${t.message} " +
                    "(API ini publik mulai Android 14/API 34; di bawah itu framework bisa menolak app biasa)"
            )
        }
    }

    /**
     * Nama yang diiklankan diambil dari sistem (Settings.Global device name, fallback
     * Build.MODEL) — tidak ada nama khusus perangkat/merk yang ditanam di kode, supaya
     * sink ini bisa dipakai di HP Android mana pun.
     */
    private fun resolveAdvertisedName(): String {
        val systemName = try {
            Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)
        } catch (t: Throwable) {
            null
        }
        return systemName?.takeIf { it.isNotBlank() } ?: Build.MODEL ?: "Android"
    }

    /**
     * setDeviceName adalah API tersembunyi (khusus sistem) di Android modern.
     * Dicoba sekali via refleksi dengan nama dari sistem; bila ditolak, dicatat di log
     * dan prototype lanjut dengan nama P2P bawaan perangkat — nama bawaan tetap sah
     * untuk gerbang discovery.
     */
    private fun trySetDeviceName(name: String) {
        try {
            val method = WifiP2pManager::class.java.getMethod(
                "setDeviceName",
                WifiP2pManager.Channel::class.java,
                String::class.java,
                WifiP2pManager.ActionListener::class.java,
            )
            method.invoke(manager, channel, name, object : WifiP2pManager.ActionListener {
                override fun onSuccess() {
                    log("Nama P2P berhasil diset ke '$name'")
                }

                override fun onFailure(reason: Int) {
                    log("setDeviceName gagal: reason=${reasonName(reason)} — lanjut nama bawaan")
                }
            })
            log("setDeviceName('$name') terpanggil via refleksi")
        } catch (t: Throwable) {
            log("setDeviceName tidak tersedia untuk app biasa (${t.javaClass.simpleName}) — lanjut dengan nama bawaan perangkat")
        }
    }

    // ---------------------------------------------------------------- P2P queries

    private fun requestPeers() {
        try {
            manager.requestPeers(channel) { list ->
                val devices = list.deviceList
                if (devices.isEmpty()) {
                    log("Daftar peer: (kosong)")
                } else {
                    log("Daftar peer: ${devices.size} perangkat")
                    for (d in devices) {
                        log("  peer: ${describeDevice(d)}")
                    }
                }
            }
        } catch (t: Throwable) {
            log("requestPeers melempar ${t.javaClass.simpleName}: ${t.message}")
        }
    }

    private fun requestConnectionInfo() {
        try {
            manager.requestConnectionInfo(channel) { info ->
                if (info == null) {
                    log("Connection info: null")
                } else {
                    log(
                        "Koneksi P2P TERBENTUK: groupFormed=${info.groupFormed}, " +
                            "isGroupOwner=${info.isGroupOwner}, " +
                            "groupOwnerAddress=${info.groupOwnerAddress?.hostAddress}"
                    )
                    if (info.groupFormed) {
                        setStatus("P2P terhubung — group owner: ${info.groupOwnerAddress?.hostAddress} — menunggu koneksi RTSP di port $RTSP_PORT…")
                    }
                }
            }
        } catch (t: Throwable) {
            log("requestConnectionInfo melempar ${t.javaClass.simpleName}: ${t.message}")
        }
    }

    private fun describeDevice(d: WifiP2pDevice): String {
        val wfd = d.wfdInfo
        val wfdStr = if (wfd != null && wfd.isEnabled) {
            ", WFD[type=${wfdTypeName(wfd.deviceType)}, port=${wfd.controlPort}, sessionAvailable=${wfd.isSessionAvailable}]"
        } else {
            ", WFD[tidak aktif/tidak ada]"
        }
        return "'${d.deviceName}' ${d.deviceAddress} status=${deviceStatus(d.status)}$wfdStr"
    }

    // ---------------------------------------------------------------- helpers

    private fun actionListener(what: String) = object : WifiP2pManager.ActionListener {
        override fun onSuccess() {
            log("$what OK")
        }

        override fun onFailure(reason: Int) {
            log("$what GAGAL: reason=${reasonName(reason)}")
        }
    }

    private fun reasonName(reason: Int): String = when (reason) {
        WifiP2pManager.ERROR -> "ERROR(0)"
        WifiP2pManager.P2P_UNSUPPORTED -> "P2P_UNSUPPORTED(1)"
        WifiP2pManager.BUSY -> "BUSY(2)"
        WifiP2pManager.NO_SERVICE_REQUESTS -> "NO_SERVICE_REQUESTS(3)"
        else -> "UNKNOWN($reason)"
    }

    private fun deviceStatus(status: Int): String = when (status) {
        WifiP2pDevice.CONNECTED -> "CONNECTED"
        WifiP2pDevice.INVITED -> "INVITED"
        WifiP2pDevice.FAILED -> "FAILED"
        WifiP2pDevice.AVAILABLE -> "AVAILABLE"
        WifiP2pDevice.UNAVAILABLE -> "UNAVAILABLE"
        else -> "UNKNOWN($status)"
    }

    private fun wfdTypeName(type: Int): String = when (type) {
        WifiP2pWfdInfo.DEVICE_TYPE_WFD_SOURCE -> "WFD_SOURCE"
        WifiP2pWfdInfo.DEVICE_TYPE_PRIMARY_SINK -> "PRIMARY_SINK"
        WifiP2pWfdInfo.DEVICE_TYPE_SECONDARY_SINK -> "SECONDARY_SINK"
        WifiP2pWfdInfo.DEVICE_TYPE_SOURCE_OR_PRIMARY_SINK -> "SOURCE_OR_PRIMARY_SINK"
        else -> "TYPE_$type"
    }
}
