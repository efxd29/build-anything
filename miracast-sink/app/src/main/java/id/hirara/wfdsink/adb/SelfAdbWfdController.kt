package id.hirara.wfdsink.adb

import android.content.Context
import io.github.muntashirakon.adb.AdbPairingRequiredException
import io.github.muntashirakon.adb.AdbStream
import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.runBlocking

/**
 * Menghubungkan app ke adbd PERANGKATNYA SENDIRI (127.0.0.1) lewat Wireless
 * Debugging (Android 11+, standar — tanpa root, tanpa PC, tanpa perangkat kedua),
 * mendorong wfd-helper.dex, dan menjalankannya sebagai UID shell supaya helper bisa
 * memanggil WifiP2pManager.setWfdInfo (izin CONFIGURE_WIFI_DISPLAY hanya dipegang
 * shell — lihat SHELL-WFD-RESEARCH.md §1–§2 dan helper/README.md untuk protokolnya).
 *
 * Blok bangunannya adalah stack ADB yang divendor dari project scrcpy-remote-mod
 * (modul :libadb + paket adb di app ini): pairing SPAKE2, identitas persisten
 * (AdbIdentity — pairing cukup sekali), koneksi TLS, stream shell, sync untuk
 * mendorong file, dan discovery port koneksi via mDNS (NsdConnectionPortDiscovery).
 * Satu-satunya perbedaan dari pemakaian yang sudah terbukti itu: host-nya
 * 127.0.0.1 (perangkat sendiri).
 *
 * Pembagian kerja: app = discovery P2P + listener RTSP + UI; helper = satu-satunya
 * pemegang setWfdInfo selama sesi. Iklan WFD dianggap AKTIF hanya setelah helper
 * melaporkan `WFD_SET_RESULT OK` dengan enabled=true.
 */
sealed interface HelperStatus {
    /** Koneksi ditolak karena perangkat belum memercayai identitas app ini. */
    data object PairingRequired : HelperStatus
    /** Pairing berhasil; identitas app sekarang dipercaya adbd — tinggal Connect. */
    data object Paired : HelperStatus
    data object Connecting : HelperStatus
    data object Connected : HelperStatus
    data object Disconnected : HelperStatus
    /** Helper hidup sebagai shell. */
    data class Booted(val uid: Int) : HelperStatus
    /** setWfdInfo diterima service; [advertised] = enabled=true pada hasil itu. */
    data class WfdSetResult(val ok: Boolean, val advertised: Boolean, val detail: String) : HelperStatus
    /** Stream helper berakhir (helper keluar / koneksi putus). */
    data object Gone : HelperStatus
    data class Error(val message: String) : HelperStatus
}

class SelfAdbWfdController(
    context: Context,
    private val onStatus: (HelperStatus) -> Unit,
    /** Setiap baris stdout helper diteruskan mentah ke sini (UI menampilkannya dengan tag terpisah). */
    private val onHelperLog: (String) -> Unit,
) {
    private val appContext = context.applicationContext
    private val connection: AdbDeviceConnection by lazy { AdbDeviceConnection.create(appContext) }
    private val io = Executors.newSingleThreadExecutor { r ->
        Thread(r, "self-adb-wfd").apply { isDaemon = true }
    }
    private val helperRunning = AtomicBoolean(false)
    private val diagnosticRunning = AtomicBoolean(false)

    @Volatile
    private var helperStream: AdbStream? = null

    /** Apakah koneksi TLS ke adbd lokal sedang hidup. */
    val isAdbConnected: Boolean
        get() = try {
            connection.isConnected
        } catch (_: Throwable) {
            false
        }

    val isHelperRunning: Boolean get() = helperRunning.get()

    val isDiagnosticRunning: Boolean get() = diagnosticRunning.get()

    /**
     * SEKALI SAJA seumur identitas app. [pairingPort] dan [pairingCode] dibaca user
     * dari Pengaturan > Opsi pengembang > Debugging nirkabel >
     * "Pair device with pairing code".
     */
    fun pair(pairingPort: Int, pairingCode: String) {
        io.execute {
            try {
                val ok = connection.pair(LOCALHOST, pairingPort, pairingCode)
                onStatus(
                    if (ok) {
                        HelperStatus.Paired
                    } else {
                        HelperStatus.Error("pairing ditolak adbd — cek kode dan port pairing")
                    }
                )
            } catch (t: Throwable) {
                onStatus(HelperStatus.Error("pairing gagal: ${t.message}"))
            }
        }
    }

    /**
     * Sambungkan TLS ke adbd lokal. Bila [connectPort] null, port dicari lewat
     * mDNS `_adb-tls-connect._tcp` yang cocok dengan alamat perangkat ini sendiri
     * (port berubah tiap Debugging nirkabel diaktifkan ulang).
     */
    fun connect(connectPort: Int?) {
        io.execute {
            try {
                onStatus(HelperStatus.Connecting)
                val port = connectPort ?: discoverOwnConnectPort()
                    ?: throw IllegalStateException(
                        "port koneksi tidak ditemukan via mDNS — isi manual dari layar Debugging nirkabel"
                    )
                // connect() mengembalikan false juga bila SUDAH tersambung — itu bukan kegagalan.
                if (!isAdbConnected && !connection.connect(LOCALHOST, port)) {
                    throw IllegalStateException("connect() gagal untuk port $port")
                }
                onStatus(HelperStatus.Connected)
            } catch (e: AdbPairingRequiredException) {
                onStatus(HelperStatus.PairingRequired)
            } catch (t: Throwable) {
                onStatus(HelperStatus.Error("connect gagal: ${t.message}"))
            }
        }
    }

    /**
     * Diagnostik izin (v3): jalankan SATU skrip shell gabungan ([DIAGNOSTIC_SCRIPT])
     * lewat stream shell BARU di koneksi ADB-diri yang sama (stream helper daemon
     * tidak diganggu), dan teruskan keluarannya baris per baris APA ADANYA ke
     * [onLine]. Tujuannya memetakan siapa saja pemegang `CONFIGURE_WIFI_DISPLAY`
     * di perangkat ini: XML privapp-permissions, grant `com.android.shell`, daftar
     * paket pemegang dari `dumpsys package`, subcommand `cmd wifi`/`cmd wifip2p`,
     * dan settings terkait cast.
     *
     * Tiap bagian dibungkus penanda `===BAGIAN n: ...===` / `===AKHIR n===` dan
     * perintah beratnya dibatasi `timeout` per bagian di dalam skrip, jadi satu
     * bagian yang menggantung tidak menghentikan bagian berikutnya. Watchdog
     * keseluruhan ([DIAGNOSTIC_TIMEOUT_MS]) menutup stream bila skrip tetap
     * belum selesai; keluaran sebagian yang sudah diterima tetap sah dan sudah
     * diteruskan ke [onLine]. [onDone] dipanggil tepat sekali di akhir.
     */
    fun runPermissionDiagnostic(
        onLine: (String) -> Unit,
        onDone: (success: Boolean, detail: String) -> Unit,
    ) {
        if (!diagnosticRunning.compareAndSet(false, true)) {
            onDone(false, "diagnostik sedang berjalan")
            return
        }
        Thread({
            var stream: AdbStream? = null
            val timedOut = AtomicBoolean(false)
            val watchdog = Thread({
                try {
                    TimeUnit.MILLISECONDS.sleep(DIAGNOSTIC_TIMEOUT_MS)
                    timedOut.set(true)
                    runCatching { stream?.close() }
                } catch (_: InterruptedException) {
                    // Selesai sebelum tenggat.
                }
            }, "wfd-diag-timeout").apply { isDaemon = true }
            var lineCount = 0
            try {
                check(isAdbConnected) { "ADB-diri belum tersambung" }
                val s = connection.openShell(DIAGNOSTIC_SCRIPT)
                stream = s
                watchdog.start()
                BufferedReader(InputStreamReader(s.openInputStream())).useLines { lines ->
                    lines.forEach { line ->
                        lineCount++
                        onLine(line)
                    }
                }
                if (timedOut.get()) {
                    onDone(false, "timeout ${DIAGNOSTIC_TIMEOUT_MS} ms — keluaran sebagian ($lineCount baris) sudah dicetak")
                } else {
                    onDone(true, "$lineCount baris diterima")
                }
            } catch (t: Throwable) {
                if (timedOut.get()) {
                    onDone(false, "timeout ${DIAGNOSTIC_TIMEOUT_MS} ms — keluaran sebagian ($lineCount baris) sudah dicetak")
                } else {
                    onDone(false, "diagnostik gagal: ${t.message}")
                }
            } finally {
                watchdog.interrupt()
                runCatching { stream?.close() }
                diagnosticRunning.set(false)
            }
        }, "wfd-diag").apply { isDaemon = true }.start()
    }

    fun disconnect() {
        io.execute {
            stopHelper()
            try {
                connection.disconnect()
            } catch (_: Throwable) {
            }
            onStatus(HelperStatus.Disconnected)
        }
    }

    /**
     * Dorong [helperDex] (isi aset wfd-helper.dex dari APK) ke perangkat lalu
     * jalankan helper sebagai daemon di stream shell yang ditahan terbuka.
     * Harus dipanggil saat [isAdbConnected] true.
     */
    fun startHelper(helperDex: ByteArray, rtspPort: Int = DEFAULT_RTSP_PORT) {
        if (helperRunning.get()) return
        io.execute {
            try {
                check(isAdbConnected) { "ADB-diri belum tersambung" }
                pushHelperIfNeeded(helperDex)
                startHelperStream(rtspPort)
            } catch (t: Throwable) {
                onStatus(HelperStatus.Error("start helper gagal: ${t.message}"))
            }
        }
    }

    /** Dorong dex lewat `sync:` (pola AdbSync dari stack yang sama); lewati bila ukuran di perangkat sudah sama. */
    private fun pushHelperIfNeeded(helperDex: ByteArray) {
        val existing = try {
            AdbSync.stat({ AdbStreamChannel(connection.openSync()) }, HELPER_REMOTE_PATH)
        } catch (_: Throwable) {
            null
        }
        if (existing != null && existing.exists && existing.size == helperDex.size) {
            onHelperLog("wfd-helper.dex sudah ada di $HELPER_REMOTE_PATH (${helperDex.size} byte) — dorong dilewati")
            return
        }
        AdbSync.push({ AdbStreamChannel(connection.openSync()) }, helperDex, HELPER_REMOTE_PATH)
        onHelperLog("wfd-helper.dex didorong ke $HELPER_REMOTE_PATH (${helperDex.size} byte)")
    }

    private fun startHelperStream(rtspPort: Int) {
        val command = "CLASSPATH=$HELPER_REMOTE_PATH app_process /system/bin " +
            "$HELPER_MAIN_CLASS --port $rtspPort --throughput $HELPER_THROUGHPUT_MBPS"
        val stream = connection.openShell(command)
        helperStream = stream
        helperRunning.set(true)
        Thread({
            try {
                BufferedReader(InputStreamReader(stream.openInputStream())).useLines { lines ->
                    lines.forEach { line ->
                        onHelperLog(line)
                        handleHelperLine(line)
                    }
                }
            } catch (_: Throwable) {
                // stream tertutup -> jatuh ke Gone di bawah
            } finally {
                helperRunning.set(false)
                helperStream = null
                onStatus(HelperStatus.Gone)
            }
        }, "wfd-helper-reader").apply { isDaemon = true }.start()
    }

    private fun handleHelperLine(line: String) {
        when {
            line.startsWith("WFDHELPER BOOT") -> {
                val uid = Regex("uid=(\\d+)").find(line)?.groupValues?.get(1)?.toIntOrNull() ?: -1
                onStatus(HelperStatus.Booted(uid))
            }
            line.startsWith("WFD_SET_RESULT OK") -> {
                val advertised = Regex("enabled=(\\w+)").find(line)?.groupValues?.get(1) == "true"
                onStatus(HelperStatus.WfdSetResult(ok = true, advertised = advertised, detail = line))
            }
            line.startsWith("WFD_SET_RESULT") -> {
                onStatus(HelperStatus.WfdSetResult(ok = false, advertised = false, detail = line))
            }
            line.startsWith("WFDHELPER FATAL") -> onStatus(HelperStatus.Error(line))
        }
    }

    /** Dipanggil app saat sesi sink mulai/berhenti (tombol Start/Stop). */
    fun setSessionAvailable(available: Boolean) {
        sendCommand(if (available) "SET_AVAILABLE" else "SET_UNAVAILABLE")
    }

    /** Akhiri sesi helper: QUIT membuat helper membersihkan iklan WFD lalu keluar; stream ditutup. */
    fun stopHelper() {
        if (!helperRunning.get() && helperStream == null) return
        sendCommand("QUIT")
        val stream = helperStream
        io.execute {
            // Beri helper waktu menjalankan pembersihannya (ia keluar sendiri
            // setelah WFDHELPER BYE); tutup paksa stream bila ia tidak keluar.
            try {
                TimeUnit.MILLISECONDS.sleep(HELPER_QUIT_GRACE_MS)
            } catch (_: InterruptedException) {
            }
            try {
                stream?.close()
            } catch (_: Throwable) {
            }
        }
    }

    @Synchronized
    private fun sendCommand(command: String) {
        val stream = helperStream ?: return
        try {
            val out = stream.openOutputStream()
            out.write("$command\n".toByteArray(Charsets.UTF_8))
            out.flush()
        } catch (t: Throwable) {
            onStatus(HelperStatus.Error("kirim perintah '$command' ke helper gagal: ${t.message}"))
        }
    }

    /**
     * Cari port koneksi adbd perangkat INI lewat mDNS: service `_adb-tls-connect._tcp`
     * yang host-nya adalah salah satu alamat IPv4 perangkat sendiri. Mengembalikan
     * null bila tidak ketemu dalam jendela discovery.
     */
    private fun discoverOwnConnectPort(): Int? {
        val ownAddresses = ownIpv4Addresses()
        if (ownAddresses.isEmpty()) return null
        val discovery = NsdConnectionPortDiscovery(appContext, DISCOVERY_DEADLINE_MS)
        for (host in ownAddresses) {
            val result = runBlocking {
                discovery.resolveConnectionPort(host, PREVIOUS_PORT_PLACEHOLDER, enabled = true)
            }
            when (result) {
                is ConnectionPortResult.Updated -> return result.port
                is ConnectionPortResult.Unchanged -> return result.port
                else -> Unit // coba alamat berikutnya
            }
        }
        return null
    }

    private fun ownIpv4Addresses(): List<String> = try {
        NetworkInterface.getNetworkInterfaces().asSequence()
            .filter { it.isUp && !it.isLoopback && !it.isVirtual }
            .flatMap { it.inetAddresses.asSequence() }
            .filterIsInstance<Inet4Address>()
            .mapNotNull { it.hostAddress }
            .filter { it != "127.0.0.1" }
            .toList()
    } catch (_: Throwable) {
        emptyList()
    }

    /** Dipanggil dari onDestroy: hentikan helper dan putuskan koneksi. */
    fun shutdown() {
        stopHelper()
        io.execute {
            try {
                connection.disconnect()
            } catch (_: Throwable) {
            }
        }
    }

    companion object {
        private const val LOCALHOST = "127.0.0.1"
        private const val HELPER_REMOTE_PATH = "/data/local/tmp/wfd-helper.dex"
        private const val HELPER_MAIN_CLASS = "id.hirara.wfdsink.helper.WfdSinkHelper"
        private const val HELPER_THROUGHPUT_MBPS = 50
        private const val DEFAULT_RTSP_PORT = 7236
        private const val DISCOVERY_DEADLINE_MS = 3_000L
        private const val HELPER_QUIT_GRACE_MS = 1_500L

        /** Tenggat keseluruhan skrip diagnostik; per bagian dibatasi `timeout` di dalam skrip. */
        private const val DIAGNOSTIC_TIMEOUT_MS = 180_000L

        /**
         * Skrip diagnostik izin WFD — SATU string yang dijalankan utuh oleh satu
         * stream `shell:`. Perintah-perintahnya dipisah newline (bukan `&&`), jadi
         * kegagalan satu perintah tidak menghentikan sisanya. `$TO` adalah awalan
         * `timeout` bila binernya ada di perangkat (toybox standar), kosong bila
         * tidak — perintah berat (dumpsys) dibatasi 30/60 detik per bagian.
         */
        private val DIAGNOSTIC_SCRIPT: String = """
            id
            TO=""
            command -v timeout >/dev/null 2>&1 && TO="timeout"
            echo '===BAGIAN 1: XML privapp-permissions CONFIGURE_WIFI_DISPLAY==='
            ${'$'}TO 30 grep -rn 'CONFIGURE_WIFI_DISPLAY' /system/etc/permissions/ /product/etc/permissions/ /vendor/etc/permissions/ /odm/etc/permissions/ 2>/dev/null
            echo '===AKHIR 1==='
            echo '===BAGIAN 2: Izin com.android.shell terkait WIFI_DISPLAY==='
            ${'$'}TO 30 dumpsys package com.android.shell 2>&1 | grep -i 'wifi_display'
            ${'$'}TO 30 dumpsys package com.android.shell 2>&1 | grep -i -C 4 'wifi_display'
            echo '===AKHIR 2==='
            echo '===BAGIAN 3: Semua paket + baris CONFIGURE_WIFI_DISPLAY (header paket lalu izinnya)==='
            ${'$'}TO 60 dumpsys package 2>&1 | grep -E 'Package \[|CONFIGURE_WIFI_DISPLAY'
            echo '===AKHIR 3==='
            echo '===BAGIAN 4: Paket pemegang CONFIGURE_WIFI_DISPLAY granted=true==='
            ${'$'}TO 60 dumpsys package 2>&1 | grep -E 'Package \[|android.permission.CONFIGURE_WIFI_DISPLAY: granted=true'
            echo '===AKHIR 4==='
            echo '===BAGIAN 5: Subcommand cmd wifi dan cmd wifip2p==='
            ${'$'}TO 30 cmd wifi help 2>&1 | head -100
            ${'$'}TO 30 cmd wifip2p help 2>&1 | head -50
            echo '===AKHIR 5==='
            echo '===BAGIAN 6: Settings global terkait cast + dumpsys wifip2p==='
            settings list global 2>&1 | grep -iE 'wifi_display|wfd|cast|miracast'
            ${'$'}TO 30 dumpsys wifip2p 2>&1 | head -60
            echo '===AKHIR 6==='
            echo '===DIAGNOSTIK SELESAI==='
        """.trimIndent()

        /** previousPort hanya formalitas pemilih port discovery; yang dipakai hasil Updated/Unchanged-nya. */
        private const val PREVIOUS_PORT_PLACEHOLDER = 5555
    }
}
