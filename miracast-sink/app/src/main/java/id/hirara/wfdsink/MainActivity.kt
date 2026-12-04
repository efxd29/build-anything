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
import android.text.InputType
import android.util.Log
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import id.hirara.wfdsink.adb.HelperStatus
import id.hirara.wfdsink.adb.SelfAdbWfdController
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Miracast Receiver (Proto) v3 — penerima Miracast/WFD umum, tanpa asumsi
 * merk/model perangkat tertentu (baik sisi sink maupun sisi sumber):
 *  - Gerbang 1 (discovery): iklankan perangkat ini sebagai WFD PRIMARY_SINK +
 *    discoverPeers. Lolos bila nama perangkat ini muncul di pemilih wireless
 *    display perangkat sumber (target tes pertama: Wireless DeX Samsung, tapi
 *    sumbernya boleh merk apa pun).
 *  - Gerbang 2 (negosiasi): ServerSocket RTSP di port 7236 yang HANYA mencatat
 *    bytes mentah yang masuk. Prototype ini sengaja TIDAK membalas protokol
 *    apa pun — balasan M1-M7 dirancang di fase berikutnya berdasarkan log.
 *
 * Perubahan v2 — siapa yang menyetel setWfdInfo:
 * Di Android <= 13, setWfdInfo dari app biasa ditolak service (izin
 * CONFIGURE_WIFI_DISPLAY hanya dipegang UID shell — lihat SHELL-WFD-RESEARCH.md).
 * Karena itu v2 menjalankan helper kecil sebagai UID shell lewat koneksi ADB ke
 * perangkat SENDIRI (Wireless Debugging standar Android 11+; stack ADB divendor
 * dari scrcpy-remote-mod, lihat paket adb). Helper yang memegang setWfdInfo;
 * app tetap memegang discovery, RTSP, dan UI. Iklan display dianggap AKTIF hanya
 * setelah helper melaporkan WFD_SET_RESULT OK (atau, di Android 14+ tempat API
 * itu publik, setelah setWfdInfo langsung dari app berhasil).
 * Bila ADB-diri belum tersambung, Start tetap menjalankan discovery + RTSP
 * seperti v1, tapi status menyatakan dengan jelas bahwa iklan display BELUM
 * aktif dan alasannya.
 *
 * Perubahan v3 — Diagnostik Izin WFD:
 * Satu tombol baru (aktif setelah ADB-diri tersambung) menjalankan SATU skrip
 * shell gabungan lewat koneksi ADB-diri yang sama
 * (SelfAdbWfdController.runPermissionDiagnostic) untuk memetakan siapa saja
 * pemegang izin CONFIGURE_WIFI_DISPLAY di perangkat ini: XML
 * privapp-permissions, grant com.android.shell, daftar paket pemegang dari
 * dumpsys package, subcommand cmd wifi / cmd wifip2p, dan settings terkait
 * cast. Semua keluarannya dicetak apa adanya ke log UI dan ke logcat tag
 * WfdDiag, per bagian dibungkus penanda ===BAGIAN n=== / ===AKHIR n===.
 * Sisanya identik v2.
 *
 * Semua kejadian penting ditulis ke logcat (tag WfdSink; baris helper dengan
 * tag WfdHelper; keluaran diagnostik izin dengan tag WfdDiag) dan ke log di layar.
 */
@SuppressLint("MissingPermission") // izin dicek manual di missingPermissions() sebelum discovery
class MainActivity : Activity() {

    companion object {
        private const val TAG = "WfdSink"
        private const val HELPER_TAG = "WfdHelper"
        private const val DIAG_TAG = "WfdDiag"
        private const val RTSP_PORT = 7236
        private const val REQ_PERMS = 1001

        // 5000 (bukan 300 seperti v2): keluaran Diagnostik Izin WFD bisa >1000
        // baris (daftar semua paket dari dumpsys) dan tidak boleh terpotong dari UI.
        private const val MAX_LOG_LINES = 5000
        private const val HELPER_ASSET = "wfd-helper.dex"
    }

    private lateinit var manager: WifiP2pManager
    private lateinit var channel: WifiP2pManager.Channel
    private lateinit var statusView: TextView
    private lateinit var adbStatusView: TextView
    private lateinit var pairingCodeInput: EditText
    private lateinit var pairingPortInput: EditText
    private lateinit var connectPortInput: EditText
    private lateinit var logView: TextView
    private lateinit var scrollView: ScrollView
    private lateinit var startButton: Button
    private lateinit var stopButton: Button
    private lateinit var diagButton: Button

    private lateinit var adbController: SelfAdbWfdController

    private val logLines = ArrayDeque<String>()
    private val rtspListener = RtspListener(RTSP_PORT) { msg -> log(msg) }

    @Volatile
    private var running = false
    private var ownDeviceName: String? = null

    // Keadaan jalur ADB-diri + helper (diperbarui dari callback controller).
    @Volatile
    private var adbConnected = false

    @Volatile
    private var helperActive = false

    /** Helper melaporkan WFD_SET_RESULT OK dengan enabled=true. */
    @Volatile
    private var helperWfdOk = false

    /** setWfdInfo langsung dari app berhasil (hanya mungkin di Android 14+). */
    @Volatile
    private var appWfdOk = false

    /** Diagnostik izin v3 sedang berjalan (tombolnya dinonaktifkan selama itu). */
    @Volatile
    private var diagRunning = false

    /** Alasan terakhir iklan belum aktif lewat helper (untuk status). */
    @Volatile
    private var helperBlockReason: String =
        "helper shell belum jalan — sambungkan ADB-diri dulu (Pair + Connect), lalu Start"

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

        adbController = SelfAdbWfdController(
            context = this,
            onStatus = { status -> handleHelperStatus(status) },
            onHelperLog = { line -> helperLog(line) },
        )

        log("Miracast Receiver (Proto) v3 siap. Android API ${Build.VERSION.SDK_INT}, perangkat: ${Build.MANUFACTURER} ${Build.MODEL}")
        log("Alur helper: nyalakan Debugging nirkabel di HP ini, Pair sekali dari panel ADB di atas, Connect, lalu Start.")
        refreshStatus()
        refreshAdbStatus()
    }

    override fun onDestroy() {
        try {
            unregisterReceiver(p2pReceiver)
        } catch (_: Exception) {
        }
        rtspListener.stop()
        if (::adbController.isInitialized) {
            adbController.shutdown()
        }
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

        // --- Panel ADB-diri (Wireless Debugging ke perangkat sendiri) ---
        adbStatusView = TextView(this).apply {
            textSize = 14f
            setPadding(0, 16, 0, 0)
            text = "ADB-diri: belum tersambung"
        }
        root.addView(adbStatusView)

        val pairRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, 8, 0, 0)
        }
        pairingCodeInput = EditText(this).apply {
            hint = "Kode pairing"
            inputType = InputType.TYPE_CLASS_NUMBER
            setSingleLine(true)
        }
        pairingPortInput = EditText(this).apply {
            hint = "Port pairing"
            inputType = InputType.TYPE_CLASS_NUMBER
            setSingleLine(true)
        }
        val pairButton = Button(this).apply {
            text = "Pair"
            setOnClickListener { onPairClicked() }
        }
        pairRow.addView(pairingCodeInput, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        pairRow.addView(pairingPortInput, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        pairRow.addView(pairButton)
        root.addView(pairRow)

        val connectRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
        }
        connectPortInput = EditText(this).apply {
            hint = "Port koneksi (kosong = cari via mDNS)"
            inputType = InputType.TYPE_CLASS_NUMBER
            setSingleLine(true)
        }
        val connectButton = Button(this).apply {
            text = "Connect"
            setOnClickListener { onConnectClicked() }
        }
        connectRow.addView(connectPortInput, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        connectRow.addView(connectButton)
        root.addView(connectRow)

        // --- Diagnostik izin WFD (v3): aktif setelah ADB-diri tersambung ---
        diagButton = Button(this).apply {
            text = "Diagnostik Izin WFD"
            isEnabled = false
            setOnClickListener { onDiagClicked() }
        }
        root.addView(diagButton)

        // --- Tombol sesi sink ---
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
        val advertised = helperWfdOk || appWfdOk
        setStatus(
            when {
                !running ->
                    "Berhenti — nama P2P perangkat: $name"
                advertised -> {
                    val via = if (helperWfdOk) "helper shell (uid 2000)" else "app langsung (API 34+)"
                    "AKTIF sebagai WFD sink — iklan display AKTIF via $via — nama P2P: $name — menunggu perangkat sumber…"
                }
                else ->
                    "Discovery + RTSP berjalan, tapi iklan display BELUM aktif — $helperBlockReason — nama P2P: $name"
            }
        )
    }

    private fun refreshAdbStatus() {
        runOnUiThread {
            adbStatusView.text = when {
                helperActive && adbConnected -> "ADB-diri: tersambung — helper shell AKTIF"
                adbConnected -> "ADB-diri: tersambung (helper belum jalan)"
                else -> "ADB-diri: belum tersambung — nyalakan Debugging nirkabel, lalu Pair (sekali) + Connect"
            }
            if (::diagButton.isInitialized) {
                diagButton.isEnabled = adbConnected && !diagRunning
            }
        }
    }

    private fun setStatus(text: String) {
        runOnUiThread { statusView.text = text }
    }

    private fun log(msg: String) {
        Log.i(TAG, msg)
        appendLogLine(msg)
    }

    /** Baris dari helper: logcat dengan tag terpisah, di UI diberi awalan "helper". */
    private fun helperLog(line: String) {
        Log.i(HELPER_TAG, line)
        appendLogLine("helper ▸ $line")
    }

    private fun appendLogLine(msg: String) {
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

    // ---------------------------------------------------------------- ADB-diri + helper

    private fun onPairClicked() {
        val code = pairingCodeInput.text.toString().trim()
        val port = pairingPortInput.text.toString().trim().toIntOrNull()
        if (code.length < 6 || port == null || port !in 1..65535) {
            log("Pair: isi kode pairing (6 digit) dan port pairing dari layar Debugging nirkabel > 'Pair device with pairing code'")
            return
        }
        log("Pairing ke ADB perangkat sendiri di port $port…")
        adbController.pair(port, code)
    }

    private fun onConnectClicked() {
        val port = connectPortInput.text.toString().trim().toIntOrNull()
        if (connectPortInput.text.toString().isNotBlank() && (port == null || port !in 1..65535)) {
            log("Connect: port koneksi tidak valid — isi angka 1..65535 atau kosongkan untuk pencarian mDNS")
            return
        }
        log(
            if (port != null) {
                "Menyambung ke ADB perangkat sendiri di port $port…"
            } else {
                "Menyambung ke ADB perangkat sendiri — mencari port koneksi via mDNS…"
            }
        )
        adbController.connect(port)
    }

    private fun handleHelperStatus(status: HelperStatus) {
        when (status) {
            HelperStatus.PairingRequired -> {
                adbConnected = false
                log("ADB-diri: perangkat belum memercayai app ini — lakukan Pair dulu (kode + port pairing dari Debugging nirkabel)")
            }
            HelperStatus.Paired -> {
                log("Pairing BERHASIL — identitas app sekarang dipercaya adbd. Tekan Connect.")
            }
            HelperStatus.Connecting -> log("ADB-diri: menyambung…")
            HelperStatus.Connected -> {
                adbConnected = true
                log("ADB-diri: TERSAMBUNG ke adbd perangkat ini (127.0.0.1)")
            }
            HelperStatus.Disconnected -> {
                adbConnected = false
                helperActive = false
                helperWfdOk = false
                log("ADB-diri: terputus")
            }
            is HelperStatus.Booted -> {
                helperActive = true
                log("Helper shell HIDUP (uid=${status.uid}) — menunggu hasil setWfdInfo darinya…")
            }
            is HelperStatus.WfdSetResult -> {
                if (status.ok && status.advertised) {
                    helperWfdOk = true
                    log("Helper: setWfdInfo DITERIMA service — iklan WFD PRIMARY_SINK AKTIF")
                } else if (status.ok) {
                    helperWfdOk = false
                    log("Helper: setWfdInfo OK tapi enabled=false (iklan dimatikan): ${status.detail}")
                } else {
                    helperWfdOk = false
                    helperBlockReason = "helper jalan tapi setWfdInfo ditolak: ${status.detail}"
                    log("Helper: setWfdInfo GAGAL — ${status.detail}")
                }
            }
            HelperStatus.Gone -> {
                if (helperActive) log("Helper shell berhenti (stream berakhir)")
                helperActive = false
                helperWfdOk = false
                if (running) {
                    helperBlockReason = "helper shell berhenti di tengah sesi — iklan display tidak lagi dipegang helper"
                }
            }
            is HelperStatus.Error -> log("ADB/helper error: ${status.message}")
        }
        refreshAdbStatus()
        refreshStatus()
    }

    // ---------------------------------------------------------------- diagnostik izin (v3)

    private fun onDiagClicked() {
        if (diagRunning) return
        if (!adbController.isAdbConnected) {
            log("Diagnostik izin: ADB-diri belum tersambung — Pair + Connect dulu, baru tombol ini aktif")
            return
        }
        diagRunning = true
        refreshAdbStatus()
        log("=== DIAGNOSTIK IZIN WFD: menjalankan skrip gabungan via ADB-diri — keluaran lengkap per bagian juga ada di logcat tag WfdDiag ===")
        adbController.runPermissionDiagnostic(
            onLine = { line -> diagLog(line) },
            onDone = { success, detail ->
                diagRunning = false
                log("=== DIAGNOSTIK IZIN WFD selesai: ${if (success) "OK" else "BERMASALAH"} — $detail ===")
                refreshAdbStatus()
            },
        )
    }

    /** Baris keluaran diagnostik: apa adanya ke log UI, dan ke logcat dengan tag WfdDiag. */
    private fun diagLog(line: String) {
        Log.i(DIAG_TAG, line)
        appendLogLine(line)
    }

    /** Isi aset wfd-helper.dex yang dibundel CI ke APK; null bila build ini tidak memuatnya. */
    private fun loadHelperDex(): ByteArray? = try {
        assets.open(HELPER_ASSET).use { it.readBytes() }
    } catch (t: Throwable) {
        log("Aset $HELPER_ASSET tidak ada di APK ini (${t.javaClass.simpleName}) — jalur helper tidak tersedia di build ini")
        null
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
        rtspListener.start()
        manager.discoverPeers(channel, actionListener("discoverPeers"))

        if (adbController.isAdbConnected) {
            // Jalur v2: helper ber-UID shell yang menyetel setWfdInfo. Iklan
            // dianggap aktif hanya setelah helper melaporkan WFD_SET_RESULT OK
            // (lihat handleHelperStatus) — bukan sejak tombol ditekan.
            helperBlockReason = "menunggu hasil setWfdInfo dari helper shell…"
            log("ADB-diri tersambung — mendorong + menjalankan helper shell untuk setWfdInfo…")
            val dex = loadHelperDex()
            if (dex != null) {
                adbController.startHelper(dex, RTSP_PORT)
            } else {
                helperBlockReason = "APK ini tidak memuat wfd-helper.dex — build tanpa langkah helper"
            }
        } else {
            // Jalur v1: discovery + RTSP tetap jalan, tapi di Android <= 13
            // setWfdInfo langsung dari app akan ditolak service — status wajib
            // menyatakan iklan BELUM aktif beserta alasannya.
            helperBlockReason =
                "helper shell tidak jalan karena ADB-diri belum tersambung — " +
                    "di Android <= 13 setWfdInfo dari app biasa ditolak (CONFIGURE_WIFI_DISPLAY hanya untuk shell). " +
                    "Sambungkan ADB-diri (Pair + Connect) lalu Stop dan Start lagi"
            log("ADB-diri BELUM tersambung — helper tidak jalan; mencoba setWfdInfo langsung dari app (hanya lolos di Android 14+)")
            applyWfdInfo(sessionAvailable = true)
        }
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
        if (helperActive || adbController.isHelperRunning) {
            // Helper membersihkan iklan WFD-nya sendiri saat QUIT.
            log("Menghentikan helper shell (QUIT) — helper membersihkan iklan WFD sebelum keluar")
            adbController.stopHelper()
            helperWfdOk = false
        } else {
            applyWfdInfo(sessionAvailable = false)
        }
        appWfdOk = false
        refreshStatus()
    }

    // ---------------------------------------------------------------- WFD (jalur langsung dari app)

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
                    appWfdOk = sessionAvailable
                    log("setWfdInfo langsung dari app OK: PRIMARY_SINK, sessionAvailable=$sessionAvailable, controlPort=$RTSP_PORT")
                    refreshStatus()
                }

                override fun onFailure(reason: Int) {
                    appWfdOk = false
                    log("setWfdInfo langsung dari app GAGAL: reason=${reasonName(reason)}")
                    refreshStatus()
                }
            })
        } catch (t: Throwable) {
            appWfdOk = false
            log(
                "setWfdInfo langsung dari app melempar ${t.javaClass.simpleName}: ${t.message} " +
                    "(di Android <= 13 ini yang diharapkan untuk app biasa — pakai jalur helper shell)"
            )
            refreshStatus()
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
