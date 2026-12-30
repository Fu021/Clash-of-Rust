package org.clashofrust.android;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import java.io.*;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.attribute.BasicFileAttributes;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;
import org.clashofrust.nativecore.mobile.Mobile;

/** Process-scoped core. Activity recreation must not restart the VPN or core. */
public final class CoreBridge {
    static { System.loadLibrary("clash_mobile"); }
    private static boolean started;
    private static String lastConfig = "";
    private static boolean ipv6Enabled = true;
    private static String routePlan = "";
    private static boolean routesInUse;
    private static long generation;

    // TunnelService serializes interface handovers. Pin the plan across establishment,
    // including the interval before ConnectivityService reports a live VPN.
    static synchronized String acquireRoutes() {
        routesInUse = true;
        return routePlan;
    }
    static synchronized void releaseRoutes() {
        routesInUse = false;
    }
    static synchronized boolean canApplyRoutes(String next) {
        return !routesInUse || routePlan.equals(next);
    }
    private static String checkedRoutes(Context context, String raw, boolean ipv6, boolean allowRouteChange) throws Exception {
        String next = Mobile.routePlan(raw, ipv6);
        if (!allowRouteChange && !canApplyRoutes(next)) {
            throw new IOException(AppLanguage.current(context).getString(R.string.vpn_routes_disconnect));
        }
        return next;
    }
    private CoreBridge() {}
    private static native String nativeColdRuntime(String root, boolean applicationRulesSupported);
    private static native String nativePrepareGeo(String resources, String runtime, boolean allowUpgrade, boolean apply);

    private static JSONObject prepareGeo(File resources, File runtime, boolean allowUpgrade, boolean apply) throws Exception {
        JSONObject response = new JSONObject(nativePrepareGeo(resources.getAbsolutePath(), runtime.getAbsolutePath(), allowUpgrade, apply));
        if (response.has("error")) throw new IOException(response.getString("error"));
        return response;
    }

    private static void copyGeoAsset(Context context, File directory, String name) throws IOException {
        try (InputStream in = context.getAssets().open(name);
             FileOutputStream out = new FileOutputStream(new File(directory, name))) {
            byte[] buffer = new byte[8192];
            int count;
            while ((count = in.read(buffer)) != -1) out.write(buffer, 0, count);
            out.getFD().sync();
        }
    }

    private static void seedGeo(Context context, File home) throws Exception {
        boolean allowUpgrade = !TunnelService.recoveryRequired(context);
        if (allowUpgrade) {
            try {
                File settings = new File(context.getFilesDir(), "client/settings.json");
                allowUpgrade = Files.notExists(settings.toPath(), LinkOption.NOFOLLOW_LINKS)
                    || !protectedMode(context);
            } catch (Exception error) {
                allowUpgrade = false;
            }
        }
        String[] databases = {"GeoIP.dat", "GeoSite.dat", "Country.mmdb", "ASN.mmdb"};
        File staging = new File(context.getCacheDir(), "geo-bundle");
        try {
            try {
                Files.createDirectories(staging.toPath());
                copyGeoAsset(context, staging, "geodata.json");
                if (!prepareGeo(staging, home, allowUpgrade, false).getBoolean("needed")) return;
                for (String name : databases) copyGeoAsset(context, staging, name);
            } catch (IOException error) {
                try {
                    prepareGeo(home, home, false, true);
                } catch (Exception recoveryError) {
                    error.addSuppressed(recoveryError);
                    throw error;
                }
                android.util.Log.w("ClashOfRust", "Kept local Geo data after APK staging failed", error);
                return;
            }
            prepareGeo(staging, home, allowUpgrade, true);
        } finally {
            for (String name : databases) new File(staging, name).delete();
            new File(staging, "geodata.json").delete();
            staging.delete();
        }
    }

    public static synchronized String start(Context context, String raw, boolean ipv6) throws Exception {
        ApplicationOwners.install(context);
        File home = new File(context.getFilesDir(), "client/runtime");
        if (!home.isDirectory() && !home.mkdirs()) throw new IOException(AppLanguage.current(context).getString(R.string.core_directory_failed));
        if (!started) {
            seedGeo(context, home);
            Mobile.setDeviceName(android.os.Build.MODEL);
        }
        String next = checkedRoutes(context, raw, ipv6, false);
        if (started) applyConfig(context, raw);
        else {
            ActiveCore.start(home.toString(), raw);
            started = true;
            // Callback quotas can be exhausted. Keep the core usable and let
            // Tailscale fall back to its own periodic network check.
            try { watchNetworks(context); }
            catch (RuntimeException error) {
                android.util.Log.w("ClashOfRust", "Network changes will be polled", error);
            }
        }
        routePlan = next;
        generation++;
        lastConfig = raw;
        ipv6Enabled = ipv6;
        return home.toString();
    }

    private static void applyConfig(Context context, String raw) throws Exception {
        if (!ActiveCore.reload(raw) || !TunnelService.connected()) return;
        // The service takes its own lock before this class.
        Context app = context.getApplicationContext();
        new android.os.Handler(android.os.Looper.getMainLooper()).post(() -> {
            try { TunnelService.start(app, true); }
            catch (RuntimeException error) {
                android.util.Log.e("ClashOfRust", "Rebuild the VPN for another core", error);
                TunnelService.stop(app);
            }
        });
    }

    // Lives as long as the core, so it is never unregistered.
    private static void watchNetworks(Context context) {
        context.getApplicationContext().getSystemService(ConnectivityManager.class).registerNetworkCallback(
            new NetworkRequest.Builder().addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN).build(),
            new ConnectivityManager.NetworkCallback() {
                @Override public void onLinkPropertiesChanged(Network network, LinkProperties value) { Mobile.networkChanged(); }
                @Override public void onLost(Network network) { Mobile.networkChanged(); }
            });
    }

    public static synchronized void reload(Context context, String raw) throws Exception {
        reload(context, raw, ipv6Enabled, false);
    }
    public static synchronized void reload(Context context, String raw, boolean ipv6) throws Exception {
        reload(context, raw, ipv6, false);
    }
    public static synchronized void reload(Context context, String raw, boolean ipv6, boolean allowRouteChange) throws Exception {
        if (!started) throw new IOException(AppLanguage.current(context).getString(R.string.core_not_started));
        String next = checkedRoutes(context, raw, ipv6, allowRouteChange);
        applyConfig(context, raw); generation++; lastConfig = raw;
        routePlan = next;
        ipv6Enabled = ipv6;
    }
    public static synchronized boolean ready() { return started; }
    static boolean restorable(Context context) {
        File runtime = new File(context.getFilesDir(), "client/runtime/config.yaml");
        File settings = new File(context.getFilesDir(), "client/settings.json");
        return runtime.isFile() && settings.isFile() && runtime.length() <= 20 * 1024 * 1024
            && settings.length() <= 10 * 1024 * 1024;
    }
    public static synchronized void restore(Context context) throws Exception {
        if (started) return;
        ProtectionRuntime.recover(context);
        JSONObject runtime = checkedRuntime(context);
        start(context, runtime.getString("config"), runtime.getBoolean("ipv6"));
    }
    private static JSONObject checkedRuntime(Context context) throws Exception {
        JSONObject response = new JSONObject(nativeColdRuntime(
            new File(context.getFilesDir(), "client").getAbsolutePath(), ApplicationOwners.supported()));
        if (response.has("error")) throw new IOException(response.getString("error"));
        return response;
    }
    static synchronized boolean vpnProtectedMode(Context context) throws Exception {
        if (!protectedMode(context)) return false;
        JSONObject runtime = checkedRuntime(context);
        if (!runtime.getBoolean("protected") || !matchesRuntime(runtime.getString("config"), runtime.getBoolean("ipv6"))) {
            throw new IOException(AppLanguage.current(context).getString(R.string.protection_unconfirmed));
        }
        return true;
    }
    static JSONObject savedSettings(Context context) throws Exception {
        var path = new File(context.getFilesDir(), "client/settings.json").toPath();
        BasicFileAttributes file = Files.readAttributes(path, BasicFileAttributes.class, LinkOption.NOFOLLOW_LINKS);
        int limit = 10 * 1024 * 1024;
        if (!file.isRegularFile() || file.size() > limit) {
            throw new IOException(AppLanguage.current(context).getString(R.string.protection_settings_large));
        }
        byte[] bytes = Files.readAllBytes(path);
        if (bytes.length > limit) throw new IOException(AppLanguage.current(context).getString(R.string.protection_settings_large));
        return new JSONObject(StandardCharsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(bytes)).toString());
    }
    static JSONObject savedProtection(JSONObject settings) throws Exception {
        if (settings.isNull("claude_protection")) return null;
        return settings.getJSONObject("claude_protection");
    }
    static boolean protectedMode(Context context) throws Exception {
        return savedProtection(savedSettings(context)) != null;
    }
    public static synchronized String config() { return lastConfig; }
    static synchronized long generation() { return generation; }
    public static synchronized boolean ipv6() { return ipv6Enabled; }
    static synchronized boolean matchesRuntime(String raw, boolean ipv6) {
        return started && ipv6Enabled == ipv6 && lastConfig.equals(raw);
    }
    public static JSONObject state(Context context) throws Exception {
        ActiveCore.restoreWithoutTunnel();
        JSONObject state = new JSONObject().put("running", ready());
        TunnelService.writeState(context, state);
        return state.put("protection", ProtectionRuntime.state())
            .put("tailscale", new JSONObject(Mobile.tailscaleStatus()))
            .put("application_routing", new JSONObject(Mobile.applicationRoutingDiagnostics()));
    }
}
