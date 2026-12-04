package id.hirara.wfdsink

import java.io.InputStream
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import kotlin.concurrent.thread

/**
 * Listener TCP mentah di port RTSP WFD (7236) untuk gerbang 2 riset.
 *
 * Tugasnya HANYA membuktikan apakah perangkat sumber (Miracast / Wireless DeX)
 * mencoba membuka negosiasi RTSP ke sink ini, dan mencatat persis bytes yang
 * dikirim source.
 * Sesuai riset, prototype ini TIDAK mengirim balasan protokol apa pun: balasan
 * M1-M7 yang benar dirancang di fase berikutnya dari log yang terkumpul di sini.
 * Mengarang respons setengah benar justru akan mengaburkan bukti.
 */
class RtspListener(
    private val port: Int,
    private val log: (String) -> Unit,
) {
    @Volatile
    private var running = false

    private var serverSocket: ServerSocket? = null
    private var acceptThread: Thread? = null

    fun start() {
        if (running) return
        running = true
        acceptThread = thread(name = "rtsp-accept") {
            try {
                val ss = ServerSocket()
                ss.reuseAddress = true
                ss.bind(InetSocketAddress(port))
                serverSocket = ss
                log("RTSP listener AKTIF di port $port (hanya mencatat, tidak membalas)")
                while (running) {
                    val socket = try {
                        ss.accept()
                    } catch (e: Exception) {
                        if (running) log("RTSP accept error: ${e.message}")
                        break
                    }
                    thread(name = "rtsp-conn") { handleConnection(socket) }
                }
            } catch (e: Exception) {
                log("RTSP listener GAGAL start di port $port: ${e.javaClass.simpleName}: ${e.message}")
            } finally {
                running = false
            }
        }
    }

    fun stop() {
        if (!running && serverSocket == null) return
        running = false
        try {
            serverSocket?.close()
        } catch (_: Exception) {
        }
        serverSocket = null
        acceptThread = null
        log("RTSP listener berhenti")
    }

    private fun handleConnection(socket: Socket) {
        val remote = "${socket.inetAddress?.hostAddress}:${socket.port}"
        log("RTSP: koneksi TCP MASUK dari $remote")
        try {
            socket.soTimeout = READ_TIMEOUT_MS
            val input: InputStream = socket.getInputStream()
            val buffer = ByteArray(MAX_CAPTURE_BYTES)
            var total = 0
            val deadline = System.currentTimeMillis() + READ_WINDOW_MS
            while (total < buffer.size && System.currentTimeMillis() < deadline) {
                val n = try {
                    input.read(buffer, total, buffer.size - total)
                } catch (e: Exception) {
                    -1 // timeout atau reset: anggap pengiriman selesai
                }
                if (n <= 0) break
                total += n
                // Request RTSP pertama biasanya < 1 KB; berhenti lebih awal bila
                // buffer sudah berisi satu request utuh (ditandai baris kosong).
                if (total >= 4 && containsHeaderEnd(buffer, total)) break
            }
            if (total > 0) {
                val data = buffer.copyOf(total)
                log("RTSP: $total byte diterima dari $remote")
                log("RTSP teks:\n" + String(data, Charsets.UTF_8))
                log("RTSP hexdump (maks 256 byte pertama):\n" + hexDump(data, 256))
            } else {
                log("RTSP: koneksi dari $remote ditutup tanpa mengirim data apa pun")
            }
        } catch (e: Exception) {
            log("RTSP: error membaca dari $remote: ${e.javaClass.simpleName}: ${e.message}")
        } finally {
            try {
                socket.close()
            } catch (_: Exception) {
            }
            log("RTSP: koneksi dari $remote ditutup (prototype tidak mengirim balasan)")
        }
    }

    private fun containsHeaderEnd(buffer: ByteArray, length: Int): Boolean {
        // Cari urutan CRLFCRLF (akhir header RTSP/HTTP-like).
        var i = 0
        while (i + 3 < length) {
            if (buffer[i] == 0x0D.toByte() && buffer[i + 1] == 0x0A.toByte() &&
                buffer[i + 2] == 0x0D.toByte() && buffer[i + 3] == 0x0A.toByte()
            ) {
                return true
            }
            i++
        }
        return false
    }

    private fun hexDump(data: ByteArray, maxBytes: Int): String {
        val limit = minOf(data.size, maxBytes)
        val sb = StringBuilder()
        var offset = 0
        while (offset < limit) {
            val rowEnd = minOf(offset + 16, limit)
            sb.append(String.format("%04x  ", offset))
            for (i in offset until rowEnd) {
                sb.append(String.format("%02x ", data[i]))
            }
            sb.append(" |")
            for (i in offset until rowEnd) {
                val c = data[i].toInt().toChar()
                sb.append(if (c.code in 32..126) c else '.')
            }
            sb.append("|")
            if (rowEnd < limit) sb.append('\n')
            offset = rowEnd
        }
        if (data.size > limit) sb.append("\n… (${data.size - limit} byte berikutnya tidak ditampilkan)")
        return sb.toString()
    }

    companion object {
        private const val MAX_CAPTURE_BYTES = 8192
        private const val READ_TIMEOUT_MS = 3000
        private const val READ_WINDOW_MS = 4000L
    }
}
