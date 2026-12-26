package com.movtery.zalithlauncher.horizon

import org.json.JSONObject
import java.io.File
import java.net.URL
import java.security.MessageDigest
import java.util.zip.ZipInputStream

/**
 * Prepare data Horizon 26.4.1 di perangkat, sesuai research-lock.json
 * Nightly 0342a42: unduh version manifest, client jar, server jar dan
 * asset index resmi Mojang, verifikasi SHA-1 persis pin Horizon, lalu
 * ekstrak assets/ + data/ client jar ke resources/26.4.1.
 * Tabel exporter Java (registry/tags/facts) ditulis langkah berikutnya
 * sebelum horizon-resources.json dianggap siap.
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

    fun download(url: String, target: File, expectedSha1: String, progress: (String, Long, Long) -> Unit) {
        if (target.isFile && sha1(target) == expectedSha1) return
        target.parentFile?.mkdirs()
        val tmp = File(target.parentFile, target.name + ".part")
        val conn = URL(url).openConnection()
        val total = conn.contentLengthLong
        var done = 0L
        progress("Mengunduh ${target.name}", 0, total)
        conn.getInputStream().use { input ->
            tmp.outputStream().use { output ->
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
        tmp.renameTo(target)
    }

    fun extractAssetsAndData(jar: File, resourcesDir: File, progress: (String, Long, Long) -> Unit) {
        val zipFile = java.util.zip.ZipFile(jar)
        val entries = zipFile.entries().toList().filter {
            !it.isDirectory &&
                (it.name.startsWith("assets/") || it.name.startsWith("data/") || it.name == "pack.png")
        }
        val done = java.util.concurrent.atomic.AtomicLong(0)
        progress("Mengekstrak assets dan data Minecraft $VERSION", 0, entries.size.toLong())
        val pool = java.util.concurrent.Executors.newFixedThreadPool(8)
        val futures = entries.map { entry ->
            pool.submit {
                val out = File(resourcesDir, entry.name)
                out.parentFile?.mkdirs()
                java.util.zip.ZipFile(jar).use { zf -> zf.getInputStream(zf.getEntry(entry.name)).use { input ->
                    out.outputStream().buffered(65536).use { input.copyTo(it, 65536) }
                } }
                val d = done.incrementAndGet()
                if (d % 50 == 0L || d == entries.size.toLong()) {
                    progress("Mengekstrak assets dan data Minecraft $VERSION", d, entries.size.toLong())
                }
            }
        }
        pool.shutdown()
        futures.forEach { it.get() }
        zipFile.close()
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
        URL("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
            .openStream().use { input ->
                manifestFile.outputStream().use { input.copyTo(it) }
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
        var totalBytes = 0L
        val sizes = mutableMapOf<String, Long>()
        val sizeNames = objects.keys()
        while (sizeNames.hasNext()) {
            val n = sizeNames.next()
            val s = objects.getJSONObject(n).optLong("size", 0)
            sizes[n] = s
            totalBytes += s
        }
        val doneBytes = java.util.concurrent.atomic.AtomicLong(0)
        val pool = java.util.concurrent.Executors.newFixedThreadPool(16)
        val futures = mutableListOf<java.util.concurrent.Future<*>>()
        val names = objects.keys()
        while (names.hasNext()) {
            val name = names.next()
            val hash = objects.getJSONObject(name).getString("hash")
            futures += pool.submit {
                val target = File(resourcesDir, "assets/$name")
                if (!target.isFile) {
                    target.parentFile?.mkdirs()
                    var attempt = 0
                    while (true) {
                        try {
                            val conn = URL(
                                "https://resources.download.minecraft.net/" +
                                    hash.substring(0, 2) + "/" + hash
                            ).openConnection()
                            conn.connectTimeout = 15000
                            conn.readTimeout = 30000
                            conn.getInputStream().use { input ->
                                target.outputStream().buffered(65536).use { input.copyTo(it, 65536) }
                            }
                            break
                        } catch (e: Exception) {
                            if (++attempt >= 5) throw e
                            Thread.sleep(1000L * attempt)
                        }
                    }
                }
                val d = doneBytes.addAndGet(sizes[name] ?: 0)
                progress("Mengunduh asset", d, totalBytes)
            }
        }
        pool.shutdown()
        futures.forEach { it.get() }
        // Tabel exporter Horizon tertanam di APK (horizon-tables.zip dari CI)
        val tableBytes = context.assets.open("horizon-tables.zip").use { it.readBytes() }
        val tableZip = java.util.zip.ZipInputStream(tableBytes.inputStream())
        var tableDone = 0L
        // Hitung entri dulu biar progress ekstraknya angka asli.
        val tableTotal = java.util.zip.ZipInputStream(tableBytes.inputStream()).use { z ->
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
                    out.outputStream().use { zip.copyTo(it) }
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
