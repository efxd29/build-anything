package id.hirara.wfdsink.helper;

import android.content.Context;
import android.net.wifi.p2p.WifiP2pManager;
import android.net.wifi.p2p.WifiP2pWfdInfo;
import android.os.Looper;
import android.os.Process;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;

/**
 * WfdSinkHelper — program {@code app_process} yang berjalan sebagai UID shell (2000)
 * dan melakukan satu-satunya pekerjaan yang tidak bisa dilakukan app biasa di
 * Android &le; 13: {@code WifiP2pManager.setWfdInfo(...)} untuk mengiklankan
 * perangkat ini sebagai WFD PRIMARY_SINK.
 *
 * <p>Kenapa bisa: service WifiP2pServiceImpl menggerbang setWfdInfo dengan izin
 * {@code android.permission.CONFIGURE_WIFI_DISPLAY} yang dicek per-UID terhadap
 * PackageManager (lihat SHELL-WFD-RESEARCH.md). UID 2000 (com.android.shell)
 * memegang izin itu secara eksplisit di AOSP, jadi proses ini — yang diluncurkan
 * lewat adb shell oleh app penerima di perangkat yang sama — lolos, sementara
 * app biasa (uid 1xxxx) mental dengan SecurityException.
 *
 * <p>Plumbing sengaja memakai {@link WifiP2pManager} asli dari system context
 * (pola yang sama dengan scrcpy-server: {@code ActivityThread.systemMain()
 * .getSystemContext()}), bukan protokol Messenger/AsyncChannel rakitan sendiri —
 * klien dan service selalu versi framework yang sama di perangkat.
 *
 * <p>Protokol kontrol: teks per baris.
 * <ul>
 *   <li>stdout helper: {@code WFDHELPER BOOT uid=<n>}, {@code WFD_SET_RESULT OK},
 *       {@code WFD_SET_RESULT FAIL reason=<n>}, {@code WFD_SET_RESULT EXCEPTION <...>},
 *       {@code WFDHELPER BYE}</li>
 *   <li>stdin dari app: {@code SET_AVAILABLE}, {@code SET_UNAVAILABLE},
 *       {@code PING} (dibalas {@code PONG}), {@code QUIT}</li>
 * </ul>
 *
 * <p>Helper adalah daemon selama sesi sink: binder channel-nya di-linkToDeath
 * oleh service, jadi ia tidak boleh one-shot. Saat QUIT / EOF stdin, ia lebih
 * dulu mematikan iklan WFD (setWfdInfo dengan enabled=false), baru keluar.
 *
 * <p>Cara menjalankan (oleh app, lewat stream shell ADB):
 * <pre>
 * CLASSPATH=/data/local/tmp/wfd-helper.dex app_process /system/bin \
 *     id.hirara.wfdsink.helper.WfdSinkHelper --port 7236 --throughput 50
 * </pre>
 */
public final class WfdSinkHelper {

    private static final int DEFAULT_CONTROL_PORT = 7236;
    private static final int DEFAULT_MAX_THROUGHPUT = 50;

    private static WifiP2pManager manager;
    private static WifiP2pManager.Channel channel;
    private static int controlPort = DEFAULT_CONTROL_PORT;
    private static int maxThroughput = DEFAULT_MAX_THROUGHPUT;

    private WfdSinkHelper() {
    }

    public static void main(String[] args) {
        parseArgs(args);
        out("WFDHELPER BOOT uid=" + Process.myUid() + " pid=" + Process.myPid()
                + " port=" + controlPort + " throughput=" + maxThroughput);
        if (Process.myUid() != 2000) {
            // Bukan shell: service hampir pasti menolak. Tetap lanjut — service
            // yang memutuskan, dan hasilnya terlihat jelas di WFD_SET_RESULT.
            out("WFDHELPER WARN uid bukan 2000 (shell); setWfdInfo mungkin ditolak service");
        }

        Looper.prepareMainLooper();

        Context ctx = systemContext();
        if (ctx == null) {
            out("WFDHELPER FATAL tidak bisa mengambil system context");
            System.exit(2);
            return;
        }

        manager = (WifiP2pManager) ctx.getSystemService(Context.WIFI_P2P_SERVICE);
        if (manager == null) {
            out("WFDHELPER FATAL WifiP2pManager null (perangkat tanpa Wi-Fi Direct?)");
            System.exit(3);
            return;
        }

        channel = manager.initialize(ctx, Looper.getMainLooper(),
                () -> out("WFDHELPER CHANNEL_DISCONNECTED"));

        // Iklan awal: sink tersedia.
        applyWfdInfo(true, true);

        Thread stdinThread = new Thread(WfdSinkHelper::stdinLoop, "wfd-helper-stdin");
        stdinThread.setDaemon(true);
        stdinThread.start();

        Looper.loop();
    }

    // ------------------------------------------------------------------ args

    private static void parseArgs(String[] args) {
        for (int i = 0; i + 1 < args.length; i += 2) {
            try {
                switch (args[i]) {
                    case "--port":
                        controlPort = Integer.parseInt(args[i + 1]);
                        break;
                    case "--throughput":
                        maxThroughput = Integer.parseInt(args[i + 1]);
                        break;
                    default:
                        out("WFDHELPER WARN arg tidak dikenal: " + args[i]);
                        break;
                }
            } catch (NumberFormatException e) {
                out("WFDHELPER WARN nilai arg tidak valid: " + args[i] + " " + args[i + 1]);
            }
        }
    }

    // ------------------------------------------------------------- stdin loop

    private static void stdinLoop() {
        try (BufferedReader reader = new BufferedReader(
                new InputStreamReader(System.in, StandardCharsets.UTF_8))) {
            String line;
            while ((line = reader.readLine()) != null) {
                switch (line.trim()) {
                    case "SET_AVAILABLE":
                        applyWfdInfo(true, true);
                        break;
                    case "SET_UNAVAILABLE":
                        applyWfdInfo(true, false);
                        break;
                    case "PING":
                        out("PONG");
                        break;
                    case "QUIT":
                        shutdown();
                        return;
                    case "":
                        break;
                    default:
                        out("WFDHELPER WARN perintah tidak dikenal: " + line.trim());
                        break;
                }
            }
            // EOF: stream ADB ditutup (app mati / koneksi putus) — jangan yatim.
            out("WFDHELPER STDIN_EOF");
            shutdown();
        } catch (Throwable t) {
            out("WFDHELPER FATAL stdin: " + t);
            System.exit(4);
        }
    }

    private static void shutdown() {
        // Bersihkan iklan WFD dulu supaya supplicant tidak terus mengiklankan
        // sink hantu setelah helper pergi.
        applyWfdInfo(false, false);
        try {
            // Beri waktu callback hasil tiba di main looper sebelum proses mati.
            Thread.sleep(800);
        } catch (InterruptedException ignored) {
        }
        out("WFDHELPER BYE");
        System.exit(0);
    }

    // ------------------------------------------------------------------ WFD

    private static void applyWfdInfo(boolean enabled, boolean sessionAvailable) {
        WifiP2pWfdInfo info = new WifiP2pWfdInfo();
        info.setEnabled(enabled);
        info.setDeviceType(WifiP2pWfdInfo.DEVICE_TYPE_PRIMARY_SINK);
        info.setSessionAvailable(sessionAvailable);
        info.setControlPort(controlPort);
        info.setMaxThroughput(maxThroughput);
        try {
            invokeSetWfdInfo(info, new WifiP2pManager.ActionListener() {
                @Override
                public void onSuccess() {
                    out("WFD_SET_RESULT OK enabled=" + enabled
                            + " sessionAvailable=" + sessionAvailable);
                }

                @Override
                public void onFailure(int reason) {
                    out("WFD_SET_RESULT FAIL reason=" + reason
                            + " enabled=" + enabled
                            + " sessionAvailable=" + sessionAvailable);
                }
            });
        } catch (Throwable t) {
            Throwable cause = (t instanceof InvocationTargetException && t.getCause() != null)
                    ? t.getCause() : t;
            out("WFD_SET_RESULT EXCEPTION " + cause.getClass().getSimpleName()
                    + ": " + cause.getMessage());
        }
    }

    /**
     * setWfdInfo adalah @SystemApi (tersembunyi dari stub SDK) di API &le; 33 dan
     * API publik mulai API 34 — refleksi membuat satu binary jalan di keduanya.
     * Dari app_process, hidden-API enforcement ala app tidak berlaku.
     */
    private static void invokeSetWfdInfo(WifiP2pWfdInfo info,
            WifiP2pManager.ActionListener listener) throws Exception {
        Method m;
        try {
            m = WifiP2pManager.class.getMethod("setWfdInfo",
                    WifiP2pManager.Channel.class, WifiP2pWfdInfo.class,
                    WifiP2pManager.ActionListener.class);
        } catch (NoSuchMethodException e) {
            m = WifiP2pManager.class.getDeclaredMethod("setWfdInfo",
                    WifiP2pManager.Channel.class, WifiP2pWfdInfo.class,
                    WifiP2pManager.ActionListener.class);
            m.setAccessible(true);
        }
        m.invoke(manager, channel, info, listener);
    }

    // --------------------------------------------------------------- context

    /** Pola scrcpy-server: system context dari ActivityThread.systemMain(). */
    private static Context systemContext() {
        try {
            Class<?> activityThread = Class.forName("android.app.ActivityThread");
            Object thread = activityThread.getMethod("systemMain").invoke(null);
            return (Context) activityThread.getMethod("getSystemContext").invoke(thread);
        } catch (Throwable t) {
            out("WFDHELPER ERROR systemContext: " + t);
            return null;
        }
    }

    // ------------------------------------------------------------------ misc

    private static void out(String line) {
        System.out.println(line);
        System.out.flush();
    }
}
