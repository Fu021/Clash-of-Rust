package org.clashofrust.android;

import java.io.IOException;
import java.util.concurrent.locks.ReentrantLock;
import org.clashofrust.nativecore.mobile.Mobile;

/**
 * Forwards to the core chosen by the configuration: the one bundled into this process, or a
 * downloaded one running as a child. The first line of the configuration names a downloaded core.
 */
final class ActiveCore {
    private static final String DOWNLOADED = "# cor-core: ";
    private static final ReentrantLock lock = new ReentrantLock();
    private static String home = "";
    private static String config = "";
    /** Empty while the bundled core is running. */
    private static volatile String program = "";
    /** The interface read by the running core, or -1. TunnelService owns the descriptor. */
    private static int tunnel = -1;
    private static boolean tunnelIpv6;
    private static long lastRestart;

    private ActiveCore() {}

    /** The message is shown to the user as it is. */
    private static final class Failure extends IOException {
        Failure(String message) { super(message); }
        @Override public String toString() { return getMessage(); }
    }

    private static native String nativeApply(String program, String home, String config, int tunnel, boolean restart);
    private static native void nativeStop();
    /** Why the child ended by itself; empty while it runs, starts or reloads. */
    private static native String nativeExit();
    private static native String nativeStatus();

    private interface Action<T> { T run() throws Exception; }
    private static <T> T locked(Action<T> action) throws Exception {
        lock.lock();
        try { return action.run(); }
        finally { lock.unlock(); }
    }

    private static String program(String raw) {
        if (!raw.startsWith(DOWNLOADED)) return "";
        int end = raw.indexOf('\n');
        return raw.substring(DOWNLOADED.length(), end < 0 ? raw.length() : end);
    }

    private static void apply(String raw, boolean restart) throws IOException {
        String error = nativeApply(program(raw), home, raw, tunnel, restart);
        if (!error.isEmpty()) throw new Failure(error);
    }

    /** Whether a child process is running, which cannot exempt single sockets from the VPN. */
    static boolean downloaded() { return !program.isEmpty(); }

    static void start(String directory, String raw) throws Exception {
        locked(() -> {
            home = directory;
            if (program(raw).isEmpty()) Mobile.start(directory, raw);
            else apply(raw, true);
            program = program(raw);
            config = raw;
            return null;
        });
    }

    /**
     * Returns whether the VPN must be rebuilt. Its interface still captures this app, so a child
     * that has just taken over cannot reach the network through it.
     */
    static boolean reload(String raw) throws Exception {
        return locked(() -> {
            String next = program(raw);
            boolean rebuild = false;
            if (next.isEmpty() && program.isEmpty()) Mobile.reload(raw);
            else if (next.isEmpty()) useBundled(raw);
            else if (program.isEmpty()) rebuild = useDownloaded(raw);
            else apply(raw, false);
            program = next;
            config = raw;
            return rebuild;
        });
    }

    private static void useBundled(String raw) throws Exception {
        nativeStop();
        try {
            Mobile.start(home, raw);
            if (tunnel >= 0) Mobile.startTun(tunnel, tunnelIpv6);
        } catch (Exception error) {
            try {
                Mobile.stop();
                apply(config, true);
            } catch (Exception restore) { error.addSuppressed(restore); }
            throw error;
        }
    }

    private static boolean useDownloaded(String raw) throws Exception {
        int previous = tunnel;
        tunnel = -1;
        try {
            Mobile.stop();
            apply(raw, true);
            return previous >= 0;
        } catch (Exception error) {
            tunnel = previous;
            try {
                Mobile.start(home, config);
                if (previous >= 0) Mobile.startTun(previous, tunnelIpv6);
            } catch (Exception restore) { error.addSuppressed(restore); }
            throw error;
        }
    }

    static void startTun(int descriptor, boolean ipv6) throws Exception {
        locked(() -> {
            if (program.isEmpty()) Mobile.startTun(descriptor, ipv6);
            else {
                tunnel = descriptor;
                try { apply(config, true); }
                catch (Exception error) { tunnel = -1; throw error; }
            }
            tunnel = descriptor;
            tunnelIpv6 = ipv6;
            return null;
        });
    }

    static void stopTun() throws Exception {
        locked(() -> {
            boolean restart = tunnel >= 0 && !program.isEmpty();
            tunnel = -1;
            // A child keeps the interface open until it ends.
            if (restart) {
                try { apply(config, true); }
                catch (Exception error) { android.util.Log.e("ClashOfRust", "Restart core process", error); }
            } else if (program.isEmpty()) Mobile.stopTun();
            return null;
        });
    }

    /** Called once a second; never waits for a start or reload. */
    static String tunReaderExit() {
        if (!lock.tryLock()) return "";
        try { return program.isEmpty() ? Mobile.tunReaderExit() : tunnel >= 0 ? nativeExit() : ""; }
        finally { lock.unlock(); }
    }

    /** Without a VPN nothing else notices that the child has ended. */
    static void restoreWithoutTunnel() {
        if (program.isEmpty() || !lock.tryLock()) return;
        try {
            long now = android.os.SystemClock.elapsedRealtime();
            if (program.isEmpty() || tunnel >= 0 || now - lastRestart < 10_000) return;
            String exit = nativeExit();
            if (exit.isEmpty()) return;
            lastRestart = now;
            android.util.Log.e("ClashOfRust", "Core process ended (" + exit + "); restarting it");
            apply(config, true);
        } catch (Exception error) {
            android.util.Log.e("ClashOfRust", "Restart core process", error);
        } finally { lock.unlock(); }
    }

    static String notificationStatus() {
        return program.isEmpty() ? Mobile.notificationStatus() : nativeStatus();
    }
}
