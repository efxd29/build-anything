package com.movtery.zalithlauncher.horizon

import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.zip.ZipInputStream

/**
 * Prepare data Horizon 26.4.1 di perangkat, sesuai research-lock.json
 * Nightly 0342a42: unduh version manifest, client jar dan asset index
 * resmi Mojang, verifikasi SHA-1 persis pin Horizon, lalu ekstrak
 * assets/ + data/ client jar ke resources/26.4.1 dan unduh asset
 * objects-nya. Tabel exporter Java tertanam di APK
 * (horizon-tables.zip dari CI).
 *
 * Anti-macet (tes #41/#44 berhenti di ujung download asset):
 * - ekstrak memakai satu ZipFile per thread, bukan buka ZipFile baru
 *   per entri (parse central directory 22 ribu entri berulang-ulang);
 * - asset diunduh ke file .part, diverifikasi ukuran + SHA-1-nya
 *   (hash object Mojang adalah SHA-1 isi file), baru di-rename;
 *   file parsial dari download terputus tidak pernah dianggap lengkap;
 * - progress byte dihitung dari byte yang benar-benar terbaca saat
 *   streaming, bukan hanya saat satu object selesai, jadi angka dan
 *   kecepatan yang tampil selalu data asli dan tidak diam membeku;
 * - semua koneksi punya timeout dan retry.
 */
object HorizonPrepare {
    const val VERSION = "26.4.1"
    const val MANIFEST_SHA1 = "2e78ccd27d8b41f8450ba452a9d47689ee544578"
    const val CLIENT_SHA1 = "c51ee711a01fe08367403248f57ab6be85b372ac"
    const val SERVER_SHA1 = "20079a472e74225dc17f924ae69eb7710b372f58"
    const val ASSET_INDEX_SHA1 = "0ce67b61b37acccf33b9851b92095c2b8343f9a9"

    fun sha1(file: File): String {
        val digest = MessageDigest.getInstance("SHA-1")
        file.inputStream().use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    private fun open(url: String): HttpURLConnection {
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.connectTimeout = 15000
        conn.readTimeout = 30000
        conn.instanceFollowRedirects = true
        return conn
    }

    fun download(url: String, target: File, expectedSha1: String, progress: (String, Long, Long) -> Unit) {
        if (target.isFile && sha1(target) == expectedSha1) return
        target.parentFile?.mkdirs()
        val tmp = File(target.parentFile, target.name + ".part")
        var attempt = 0
        while (true) {
            try {
                val conn = open(url)
                val total = conn.contentLengthLong
                var done = 0L
                progress("Mengunduh ${target.name}", 0, total)
                conn.inputStream.use { input ->
                    tmp.outputStream().buffered(65536).use { output ->
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            val read = input.read(buffer)
                            if (read < 0) break
                            output.write(buffer, 0, read)
                            done += read
                            progress("Mengunduh ${target.name}", done, total)
                        }
                    }
                }
                val actual = sha1(tmp)
                require(actual == expectedSha1) {
                    "${target.name} SHA-1 tidak cocok: $actual != $expectedSha1"
                }
                if (target.exists()) target.delete()
                check(tmp.renameTo(target)) { "Gagal memasang ${target.name}" }
                return
            } catch (e: Exception) {
                if (++attempt >= 5) throw e
                Thread.sleep(1000L * attempt)
            }
        }
    }

    fun extractAssetsAndData(jar: File, resourcesDir: File, progress: (String, Long, Long) -> Unit) {
        val entries = java.util.zip.ZipFile(jar).use { zipFile ->
            zipFile.entries().toList().filter {
                !it.isDirectory &&
                    (it.name.startsWith("assets/") || it.name.startsWith("data/") || it.name == "pack.png")
            }.map { it.name to it.size }
        }
        val done = java.util.concurrent.atomic.AtomicLong(0)
        progress("Mengekstrak assets dan data Minecraft $VERSION", 0, entries.size.toLong())
        // Satu ZipFile per thread: membuka ZipFile memparse seluruh
        // central directory, jadi per entri itu 22 ribu kali parse.
        val localZip = ThreadLocal<java.util.zip.ZipFile>()
        val pool = java.util.concurrent.Executors.newFixedThreadPool(8)
        try {
            val futures = entries.map { (name, size) ->
                pool.submit {
                    val out = File(resourcesDir, name)
                    // Sudah lengkap dari prepare sebelumnya: lewati.
                    if (!(out.isFile && size >= 0 && out.length() == size)) {
                        out.parentFile?.mkdirs()
                        val tmp = File(out.parentFile, out.name + ".part")
                        val zf = localZip.get() ?: java.util.zip.ZipFile(jar).also { localZip.set(it) }
                        zf.getInputStream(zf.getEntry(name)).use { input ->
                            tmp.outputStream().buffered(65536).use { input.copyTo(it, 65536) }
                        }
                        if (out.exists()) out.delete()
                        tmp.renameTo(out)
                    }
                    val d = done.incrementAndGet()
                    if (d % 50 == 0L || d == entries.size.toLong()) {
                        progress("Mengekstrak assets dan data Minecraft $VERSION", d, entries.size.toLong())
                    }
                }
            }
            futures.forEach { it.get() }
        } finally {
            pool.shutdown()
        }
    }

    /** Unduh + ekstrak data resmi Mojang ke resourcesDir. */
    fun prepare(
        context: android.content.Context,
        gameDir: File,
        resourcesDir: File,
        progress: (String, Long, Long) -> Unit
    ) {
        val cache = File(gameDir, "prepare-cache").apply { mkdirs() }
        val manifestFile = File(cache, "version_manifest.json")
        progress("Mengunduh manifest Mojang", 0, 0)
        var manifestAttempt = 0
        while (true) {
            try {
                open("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
                    .inputStream.use { input ->
                        manifestFile.outputStream().use { input.copyTo(it) }
                    }
                break
            } catch (e: Exception) {
                if (++manifestAttempt >= 5) throw e
                Thread.sleep(1000L * manifestAttempt)
            }
        }
        val versionUrl = versionJsonUrl(JSONObject(manifestFile.readText()))
        val versionFile = File(cache, "$VERSION.json")
        download(versionUrl, versionFile, MANIFEST_SHA1, progress)
        val version = JSONObject(versionFile.readText())
        val downloads = version.getJSONObject("downloads")
        val clientJar = File(cache, "client.jar")
        download(downloads.getJSONObject("client").getString("url"), clientJar, CLIENT_SHA1, progress)
        // Server jar tidak diunduh di aplikasi: tabel exporter yang
        // membutuhkannya sudah tertanam dari CI (horizon-tables.zip).
        val assetIndex = version.getJSONObject("assetIndex")
        val assetIndexFile = File(cache, "asset-index.json")
        download(assetIndex.getString("url"), assetIndexFile, ASSET_INDEX_SHA1, progress)
        resourcesDir.mkdirs()
        extractAssetsAndData(clientJar, resourcesDir, progress)
        // Asset objects (suara/font/lang) dari resources.download.minecraft.net
        val objects = JSONObject(assetIndexFile.readText()).getJSONObject("objects")
        // Progress asset pakai byte asli dari ukuran tiap object di
        // asset index Mojang, bukan karangan.
        data class AssetObject(val name: String, val hash: String, val size: Long)
        val assetObjects = mutableListOf<AssetObject>()
        var totalBytes = 0L
        val names = objects.keys()
        while (names.hasNext()) {
            val name = names.next()
            val obj = objects.getJSONObject(name)
            val size = obj.optLong("size", 0)
            assetObjects += AssetObject(name, obj.getString("hash"), size)
            totalBytes += size
        }
        // Byte yang sudah lengkap di disk dihitung di awal, sisanya
        // bertambah dari byte streaming yang benar-benar terbaca.
        val doneBytes = java.util.concurrent.atomic.AtomicLong(0)
        val missing = assetObjects.filter { asset ->
            val target = File(resourcesDir, "assets/${asset.name}")
            if (target.isFile && target.length() == asset.size) {
                doneBytes.addAndGet(asset.size)
                false
            } else {
                true
            }
        }
        progress("Mengunduh asset", doneBytes.get(), totalBytes)
        val pool = java.util.concurrent.Executors.newFixedThreadPool(8)
        try {
            val futures = missing.map { asset ->
                pool.submit {
                    val target = File(resourcesDir, "assets/${asset.name}")
                    target.parentFile?.mkdirs()
                    val tmp = File(target.parentFile, target.name + ".part")
                    var attempt = 0
                    while (true) {
                        var counted = 0L
                        try {
                            val conn = open(
                                "https://resources.download.minecraft.net/" +
                                    asset.hash.substring(0, 2) + "/" + asset.hash
                            )
                            conn.inputStream.use { input ->
                                tmp.outputStream().buffered(65536).use { output ->
                                    val buffer = ByteArray(64 * 1024)
                                    while (true) {
                                        val read = input.read(buffer)
                                        if (read < 0) break
                                        output.write(buffer, 0, read)
                                        counted += read
                                        val d = doneBytes.addAndGet(read.toLong())
                                        progress("Mengunduh asset", d, totalBytes)
                                    }
                                }
                            }
                            check(tmp.length() == asset.size) {
                                "Ukuran asset ${asset.name} ${tmp.length()} != ${asset.size}"
                            }
                            check(sha1(tmp) == asset.hash) {
                                "SHA-1 asset ${asset.name} tidak cocok"
                            }
                            if (target.exists()) target.delete()
                            check(tmp.renameTo(target)) { "Gagal memasang asset ${asset.name}" }
                            break
                        } catch (e: Exception) {
                            // Byte percobaan gagal tidak dihitung dua kali.
                            if (counted > 0) doneBytes.addAndGet(-counted)
                            tmp.delete()
                            if (++attempt >= 5) throw e
                            Thread.sleep(1000L * attempt)
                        }
                    }
                }
            }
            futures.forEach { it.get() }
        } finally {
            pool.shutdown()
        }
        // Tabel exporter Horizon tertanam di APK (horizon-tables.zip dari CI)
        val tableBytes = context.assets.open("horizon-tables.zip").use { it.readBytes() }
        val tableZip = ZipInputStream(tableBytes.inputStream())
        var tableDone = 0L
        // Hitung entri dulu biar progress ekstraknya angka asli.
        val tableTotal = ZipInputStream(tableBytes.inputStream()).use { z ->
            var c = 0L
            while (true) {
                val e = z.nextEntry ?: break
                if (!e.isDirectory) c++
                z.closeEntry()
            }
            c
        }
        progress("Memasang tabel Horizon $VERSION", 0, tableTotal)
        tableZip.use { zip ->
            while (true) {
                val entry = zip.nextEntry ?: break
                if (!entry.isDirectory) {
                    val out = File(resourcesDir, entry.name)
                    out.parentFile?.mkdirs()
                    val tmp = File(out.parentFile, out.name + ".part")
                    tmp.outputStream().buffered(65536).use { zip.copyTo(it, 65536) }
                    if (out.exists()) out.delete()
                    tmp.renameTo(out)
                    tableDone++
                    if (tableDone % 50 == 0L || tableDone == tableTotal) {
                        progress("Memasang tabel Horizon $VERSION", tableDone, tableTotal)
                    }
                }
                zip.closeEntry()
            }
        }
        check(File(resourcesDir, "horizon-resources.json").isFile) {
            "horizon-resources.json tidak ada sesudah prepare"
        }
        progress("Prepare Minecraft $VERSION selesai", 1, 1)
    }

    fun versionJsonUrl(manifest: JSONObject): String {
        val versions = manifest.getJSONArray("versions")
        for (i in 0 until versions.length()) {
            val version = versions.getJSONObject(i)
            if (version.getString("id") == VERSION) return version.getString("url")
        }
        error("Versi $VERSION tidak ada di manifest Mojang")
    }
}
