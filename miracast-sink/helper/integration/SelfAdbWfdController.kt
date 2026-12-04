package id.hirara.wfdsink.adb

import android.content.Context
import io.github.muntashirakon.adb.AbsAdbConnectionManager
import io.github.muntashirakon.adb.AdbStream
import java.io.BufferedReader
import java.io.InputStreamReader
import java.security.PrivateKey
import java.security.cert.Certificate
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * SKETSA INTEGRASI — belum terhubung ke modul app; ini pola yang harus diikuti
 * saat dijadikan kode sungguhan. Lihat ../SHELL-WFD-RESEARCH.md §4.
 *
 * Menghubungkan app ke adbd PERANGKATNYA SENDIRI (127.0.0.1) lewat Wireless
 * Debugging, mendorong wfd-helper.dex, dan menjalankannya sebagai UID shell
 * supaya helper bisa memanggil WifiP2pManager.setWfdInfo (izin
 * CONFIGURE_WIFI_DISPLAY hanya dipegang shell — riset §1–§2).
 *
 * Semua blok bangunannya disalin dari pola yang sudah terbukti di
 * ~/workspace/scrcpy-remote-mod/src:
 *  - libadb-android vendored (third_party/libadb): pair() SPAKE2, connect TLS
 *    (A_STLS), openStream("shell:...")
 *  - AdbIdentity.kt: kunci RSA + sertifikat self-signed persisten di
 *    penyimpanan privat app -> pairing cukup SEKALI
 *  - AdbDeviceConnection.kt: subclass AbsAdbConnectionManager + runShellCommand
 *  - NsdConnectionPortDiscovery.kt: temukan port koneksi dari mDNS
 *    "_adb-tls-connect._tcp" (port berubah tiap Wireless Debugging diaktifkan)
 *
 * Perbedaan satu-satunya dari pemakaian yang sudah terbukti itu: host-nya
 * 127.0.0.1 (perangkat sendiri), bukan perangkat lain.
 */
private const val LOCALHOST = "127.0.0.1"
private const val HELPER_REMOTE_PATH = "/data/local/tmp/wfd-helper.dex"
private const val HELPER_MAIN_CLASS = "id.hirara.wfdsink.helper.WfdSinkHelper"

sealed interface HelperStatus {
    data object PairingRequired : HelperStatus
    data object Connecting : HelperStatus
    data class Booted(val uid: Int) : HelperStatus
    data object WfdSetOk : HelperStatus
    data class WfdSetFailed(val detail: String) : HelperStatus
    data object Gone : HelperStatus
    data class Error(val message: String) : HelperStatus
}

/** Identitas ADB persisten — SALIN pola AdbIdentity.kt dari scrcpy-remote-mod. */
interface SelfAdbIdentity {
    fun privateKey(): PrivateKey
    fun certificate(): Certificate
}

class SelfAdbConnection(
    private val identity: SelfAdbIdentity,
    deviceName: String,
) : AbsAdbConnectionManager() {
    init {
        setApi(android.os.Build.VERSION.SDK_INT)
        setTimeout(10, java.util.concurrent.TimeUnit.SECONDS)
        // Handshake bisa menunggu manusia menekan "Allow" — beri waktu manusiawi.
        setUserAuthorisationTimeout(60, java.util.concurrent.TimeUnit.SECONDS)
    }

    override fun getPrivateKey(): PrivateKey = identity.privateKey()
    override fun getCertificate(): Certificate = identity.certificate()
    override fun getDeviceName(): String = "Miracast Receiver"
}

class SelfAdbWfdController(
    context: Context,
    identity: SelfAdbIdentity,
    private val onStatus: (HelperStatus) -> Unit,
) {
    private val connection = SelfAdbConnection(identity, "Miracast Receiver")
    private val io = Executors.newSingleThreadExecutor { r ->
        Thread(r, "self-adb-wfd").apply { isDaemon = true }
    }
    private val running = AtomicBoolean(false)

    @Volatile
    private var helperStream: AdbStream? = null

    /**
     * SEKALI SAJA seumur identitas app. [pairingPort] dan [pairingCode] dibaca
     * user dari Pengaturan > Opsi pengembang > Debugging nirkabel >
     * "Pair device with pairing code".
     */
    fun pair(pairingPort: Int, pairingCode: String) {
        io.execute {
            try {
                val ok = connection.pair(LOCALHOST, pairingPort, pairingCode)
                onStatus(if (ok) HelperStatus.Connecting else HelperStatus.Error("pairing ditolak adbd"))
            } catch (t: Throwable) {
                onStatus(HelperStatus.Error("pairing gagal: ${t.message}"))
            }
        }
    }

    /**
     * Sambungkan ke adbd lokal lalu jalankan helper. [connectPort] = port
     * Wireless Debugging saat ini (dari layar Debugging nirkabel, atau hasil
     * discovery mDNS "_adb-tls-connect._tcp" — pola NsdConnectionPortDiscovery).
     * [helperDex] = isi aset wfd-helper.dex dari APK.
     */
    fun connectAndStartHelper(connectPort: Int, helperDex: ByteArray, rtspPort: Int = 7236) {
        io.execute {
            try {
                onStatus(HelperStatus.Connecting)
                if (!connection.isConnected) {
                    check(connection.connect(LOCALHOST, connectPort)) { "connect() mengembalikan false" }
                }
                pushHelper(helperDex)
                startHelper(rtspPort)
            } catch (t: Throwable) {
                onStatus(HelperStatus.Error("start helper gagal: ${t.message}"))
            }
        }
    }

    /** Dorong dex lewat stream shell sekali pakai: `cat > path`, tulis bytes, tutup = EOF. */
    private fun pushHelper(helperDex: ByteArray) {
        val stream = connection.openStream("shell:cat > $HELPER_REMOTE_PATH")
        stream.openOutputStream().use { out ->
            out.write(helperDex)
            out.flush()
        }
        // Menutup stream memberi EOF ke cat; tunggu prompt selesai dibaca habis.
        stream.openInputStream().use { it.readBytes() }
    }

    private fun startHelper(rtspPort: Int) {
        val command = "CLASSPATH=$HELPER_REMOTE_PATH app_process /system/bin " +
            "$HELPER_MAIN_CLASS --port $rtspPort --throughput 50"
        val stream = connection.openStream("shell:$command")
        helperStream = stream
        running.set(true)
        Thread({
            try {
                BufferedReader(InputStreamReader(stream.openInputStream())).useLines { lines ->
                    lines.forEach { line -> handleHelperLine(line) }
                }
            } catch (_: Throwable) {
                // stream tertutup -> jatuh ke Gone di bawah
            } finally {
                running.set(false)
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
            line.startsWith("WFD_SET_RESULT OK") -> onStatus(HelperStatus.WfdSetOk)
            line.startsWith("WFD_SET_RESULT") -> onStatus(HelperStatus.WfdSetFailed(line))
            line.startsWith("WFDHELPER FATAL") -> onStatus(HelperStatus.Error(line))
        }
    }

    /** Dipanggil app saat sesi sink mulai/berhenti (tombol Start/Stop). */
    fun setSessionAvailable(available: Boolean) {
        sendCommand(if (available) "SET_AVAILABLE" else "SET_UNAVAILABLE")
    }

    /** Akhiri sesi: helper membersihkan iklan WFD lalu keluar; stream ditutup. */
    fun stopHelper() {
        sendCommand("QUIT")
        // Helper keluar sendiri setelah BYE; reader thread akan melaporkan Gone.
    }

    @Synchronized
    private fun sendCommand(command: String) {
        val stream = helperStream ?: return
        try {
            val out = stream.openOutputStream()
            out.write("$command\n".toByteArray(Charsets.UTF_8))
            out.flush()
        } catch (t: Throwable) {
            onStatus(HelperStatus.Error("kirim perintah '$command' gagal: ${t.message}"))
        }
    }
}
