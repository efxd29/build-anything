import java.io.FileInputStream;
import java.lang.instrument.Instrumentation;

/**
 * Pelican native-backend guard for the Android Java 8 runtime.
 *
 * Proven on device 2026-12-27: the Java 8 network init path
 * (InetAddress.getLocalHost() and the same call inside a Minecraft
 * 1.16.5 server) executes close(0), then tries to open
 * /proc/net/ipv6_route (EACCES on Android). The next jar the
 * extension classloader opens (lib/ext/nashorn.jar) lands on fd 0,
 * so the Minecraft console reader executes jar bytes as commands
 * and real console input (say/stop) never reaches the server.
 * This happens with pipe stdin and with a PTY controlling terminal
 * alike; the PTY alone does not fix it.
 *
 * Wings gives every server a PTY as controlling terminal, so
 * /dev/tty is the console. Replacing System.in with a fresh
 * /dev/tty stream in premain (before the server main and before
 * network init) makes the console reader read the terminal on a
 * different fd, immune to fd 0 being closed and reused.
 *
 * If /dev/tty cannot be opened (pipe fallback, no controlling
 * terminal) System.in is left untouched.
 */
public class Fd0Guard {
    public static void premain(String args, Instrumentation inst) {
        try {
            System.setIn(new FileInputStream("/dev/tty"));
        } catch (Throwable t) {
            System.err.println("fd0guard: /dev/tty unavailable, System.in unchanged: " + t);
        }
    }
}
