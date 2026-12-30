package org.clashofrust.android;

import android.app.UiAutomation;
import android.content.Context;
import android.content.ContextWrapper;
import android.net.VpnService;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.system.Os;
import android.system.OsConstants;
import android.util.Log;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Proxy;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.List;
import java.util.concurrent.TimeUnit;
import org.junit.Test;
import org.junit.runner.RunWith;

/** Records what Android lets a core started from the app's own files do. Never fails by itself. */
@RunWith(AndroidJUnit4.class)
public class CoreProcessProbe {
    private static final String TAG = "CoreProcessProbe";
    private static final int CONTROLLER = 19390;
    private static final int MIXED = 17990;
    private final StringBuilder report = new StringBuilder();
    private final UiAutomation automation = InstrumentationRegistry.getInstrumentation().getUiAutomation();
    private interface Step { Object run() throws Exception; }

    private void record(String name, Step step) {
        String line;
        try { line = name + ": " + step.run(); }
        catch (Throwable error) { line = name + ": FAILED " + Log.getStackTraceString(error); }
        Log.i(TAG, line);
        report.append(line).append('\n');
    }

    private String shell(String command) throws IOException {
        try (InputStream input = new ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command))) {
            return new String(input.readAllBytes(), StandardCharsets.UTF_8).trim();
        }
    }

    private static String get(String url, Proxy proxy) throws IOException {
        HttpURLConnection connection = (HttpURLConnection) new URL(url).openConnection(proxy);
        connection.setConnectTimeout(5000);
        connection.setReadTimeout(10000);
        try {
            int status = connection.getResponseCode();
            InputStream body = status < 400 ? connection.getInputStream() : connection.getErrorStream();
            String text = body == null ? "" : new String(body.readAllBytes(), StandardCharsets.UTF_8);
            return status + " " + text.substring(0, Math.min(text.length(), 200));
        } finally { connection.disconnect(); }
    }

    /** An HTTP proxy that answers every tunnelled request itself, naming the requested target. */
    private static void serveProxy(ServerSocket server) {
        while (true) {
            try (Socket client = server.accept()) {
                client.setSoTimeout(5000);
                BufferedReader input = new BufferedReader(
                    new InputStreamReader(client.getInputStream(), StandardCharsets.US_ASCII));
                String target = input.readLine();
                for (String line = target; line != null && !line.isEmpty(); ) line = input.readLine();
                client.getOutputStream().write("HTTP/1.1 200 OK\r\n\r\n".getBytes(StandardCharsets.US_ASCII));
                for (String line = input.readLine(); line != null && !line.isEmpty(); ) line = input.readLine();
                client.getOutputStream().write(("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: "
                    + target.length() + "\r\n\r\n" + target).getBytes(StandardCharsets.US_ASCII));
            } catch (IOException error) {
                if (server.isClosed()) return;
            }
        }
    }

    private static String config(int upstream, String tun) {
        return "mixed-port: " + MIXED + "\nexternal-controller: 127.0.0.1:" + CONTROLLER + "\nsecret: probe\n"
            + "log-level: debug\nmode: rule\nipv6: false\n"
            + "dns: {enable: true, enhanced-mode: fake-ip, fake-ip-range: 198.18.0.1/16, nameserver: [8.8.8.8]}\n"
            + "proxies: [{name: local, type: http, server: 127.0.0.1, port: " + upstream + "}]\n"
            + "rules: ['DOMAIN,probe.test,local', 'MATCH,DIRECT']\n" + tun;
    }

    private void withCore(List<String> command, File home, FileDescriptor tun, Step step) throws Exception {
        File output = new File(home, "output.txt");
        ProcessBuilder builder = new ProcessBuilder(command).directory(home).redirectOutput(output);
        FileDescriptor saved = null;
        if (tun == null) builder.redirectErrorStream(true);
        else {
            // Standard error is the only spare descriptor a Java child can inherit.
            saved = Os.dup(FileDescriptor.err);
            Os.dup2(tun, 2);
            builder.redirectError(ProcessBuilder.Redirect.INHERIT);
        }
        java.lang.Process process;
        try { process = builder.start(); }
        finally { if (saved != null) { Os.dup2(saved, 2); Os.close(saved); } }
        try {
            long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(20);
            String version = null;
            while (version == null && process.isAlive() && System.nanoTime() < deadline) {
                try { version = get("http://127.0.0.1:" + CONTROLLER + "/version?token=probe", Proxy.NO_PROXY); }
                catch (IOException error) { Thread.sleep(100); }
            }
            report.append("controller: ").append(version).append(", alive: ").append(process.isAlive()).append('\n');
            if (version != null) step.run();
        } finally {
            process.destroy();
            if (!process.waitFor(5, TimeUnit.SECONDS)) process.destroyForcibly();
            report.append("exit: ").append(process.waitFor()).append("\noutput:\n");
            String text = new String(Files.readAllBytes(output.toPath()), StandardCharsets.UTF_8);
            report.append(text, 0, Math.min(text.length(), 6000)).append('\n');
        }
    }

    @Test public void downloadedCoreRunsFromAppFiles() throws Exception {
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        File home = new File(context.getFilesDir(), "core-probe");
        File program = new File(home, "core");
        try (ServerSocket upstream = new ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))) {
            assertTrue(home.isDirectory() || home.mkdirs());
            Thread server = new Thread(() -> serveProxy(upstream));
            server.setDaemon(true);
            server.start();
            try (InputStream input = new ParcelFileDescriptor.AutoCloseInputStream(
                    automation.executeShellCommand("cat /data/local/tmp/core-probe"))) {
                Files.copy(input, program.toPath(), StandardCopyOption.REPLACE_EXISTING);
            }
            assertTrue(program.setExecutable(true));
            report.append("API ").append(Build.VERSION.SDK_INT).append(", ").append(program.length()).append(" bytes\n");
            record("direct start", () -> new ProcessBuilder(program.getPath(), "-v").start().waitFor());
            String linker = "/system/bin/" + (Process.is64Bit() ? "linker64" : "linker");
            File settings = new File(home, "config.yaml");
            List<String> command = List.of(linker, program.getPath(), "-d", home.getPath(), "-f", settings.getPath());
            Proxy proxy = new Proxy(Proxy.Type.HTTP, new InetSocketAddress("127.0.0.1", MIXED));
            Files.write(settings.toPath(), config(upstream.getLocalPort(), "").getBytes(StandardCharsets.UTF_8));
            record("linker start", () -> {
                withCore(command, home, null, () -> {
                    record("proxied", () -> get("http://probe.test/", proxy));
                    record("direct outbound", () -> get("http://www.gstatic.com/generate_204", proxy));
                    return null;
                });
                return "done";
            });
            record("VPN", () -> vpn(context, command, home, settings, upstream.getLocalPort()));
        } catch (Throwable error) {
            report.append("setup: ").append(Log.getStackTraceString(error));
        } finally {
            Files.deleteIfExists(program.toPath());
            File output = new File(context.getExternalFilesDir(null), "core-probe.txt");
            Files.write(output.toPath(), report.toString().getBytes(StandardCharsets.UTF_8));
        }
    }

    private Object vpn(Context context, List<String> command, File home, File settings, int upstream) throws Exception {
        report.append("consent: ").append(VpnService.prepare(context) == null).append('\n');
        TunnelService service = new TunnelService();
        java.lang.reflect.Method attach = ContextWrapper.class.getDeclaredMethod("attachBaseContext", Context.class);
        attach.setAccessible(true);
        attach.invoke(service, context);
        try (ParcelFileDescriptor tun = service.new Builder().setSession("core-probe").setMtu(1500)
                .addAddress("198.18.0.1", 30).addDnsServer("198.18.0.2").addRoute("0.0.0.0", 0)
                .addDisallowedApplication(context.getPackageName()).establish()) {
            if (tun == null) return "not established";
            Files.write(settings.toPath(), config(upstream, "tun: {enable: true, file-descriptor: 2, mtu: 1500, "
                + "stack: system, auto-route: false, auto-detect-interface: false, dns-hijack: ['any:53']}\n")
                .getBytes(StandardCharsets.UTF_8));
            withCore(command, home, tun.getFileDescriptor(), () -> {
                Thread.sleep(2000);
                record("routes", () -> shell("ip rule show"));
                record("shell to proxy", () -> shell("curl -sS -m 10 http://probe.test/"));
                record("shell to internet",
                    () -> shell("curl -sS -m 10 -o /dev/null -w %{http_code} http://www.gstatic.com/generate_204"));
                return null;
            });
            return "original descriptor still open: " + (Os.fcntlInt(tun.getFileDescriptor(), OsConstants.F_GETFD, 0) >= 0);
        }
    }

    private static void assertTrue(boolean value) { if (!value) throw new AssertionError(); }
}
