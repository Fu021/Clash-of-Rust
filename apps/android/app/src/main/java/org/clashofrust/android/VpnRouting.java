package org.clashofrust.android;

import android.net.*;
import android.content.Context;
import java.io.IOException;
import java.net.Inet4Address;
import java.net.Inet6Address;
import java.net.InetAddress;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Wait for ordered system callbacks, rather than an old VPN capability snapshot. */
final class VpnRouting extends ConnectivityManager.NetworkCallback implements AutoCloseable {
    private final ConnectivityManager manager;
    private final Context languageContext;
    private final String previousInterface;
    private final boolean ipv6;
    private final Set<String> expectedRoutes = new HashSet<>();
    private final CountDownLatch ready=new CountDownLatch(1);
    private static final class Snapshot {
        NetworkCapabilities capabilities;
        LinkProperties links;
    }
    private final java.util.Map<Network, Snapshot> networks = new java.util.HashMap<>();
    private volatile String interfaceName;

    VpnRouting(Context context, String previousInterface, boolean ipv6,
               VpnService.Builder builder, String plan) throws IOException {
        if (plan.isEmpty()) plan = ipv6 ? "0.0.0.0/0,::/0" : "0.0.0.0/0";
        // The core produces numeric prefixes. Normalize both sides using InetAddress
        // so IPv6 compression does not affect the readiness check.
        for (String entry : plan.split(",")) {
            int slash = entry.indexOf('/');
            InetAddress address = InetAddress.getByName(entry.substring(0, slash));
            int length = Integer.parseInt(entry.substring(slash + 1));
            builder.addRoute(address, length);
            expectedRoutes.add(address.getHostAddress() + "/" + length);
        }
        manager=context.getSystemService(ConnectivityManager.class);
        languageContext=context.getApplicationContext();
        this.previousInterface=previousInterface;
        this.ipv6=ipv6;
        manager.registerNetworkCallback(new NetworkRequest.Builder()
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            .addTransportType(NetworkCapabilities.TRANSPORT_VPN).build(), this);
    }
    @Override public synchronized void onAvailable(Network value) {
        networks.putIfAbsent(value, new Snapshot());
    }
    @Override public synchronized void onCapabilitiesChanged(Network value,NetworkCapabilities snapshot) {
        Snapshot current = networks.get(value);
        if (current == null) return;
        current.capabilities = snapshot;
        check(current);
    }
    @Override public synchronized void onLinkPropertiesChanged(Network value,LinkProperties snapshot) {
        Snapshot current = networks.get(value);
        if (current == null) return;
        current.links = snapshot;
        check(current);
    }
    @Override public synchronized void onLost(Network value) {
        networks.remove(value);
    }
    private void check(Snapshot snapshot) {
        NetworkCapabilities capabilities = snapshot.capabilities;
        LinkProperties links = snapshot.links;
        if (capabilities==null || links==null || !capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) return;
        String name=links.getInterfaceName();
        if (name==null || name.isEmpty() || name.equals(previousInterface)) return;
        boolean address4=false,address6=false;
        for (LinkAddress address:links.getLinkAddresses()) {
            if (address.getAddress() instanceof Inet4Address
                && "198.18.0.1".equals(address.getAddress().getHostAddress())) address4=true;
            if (address.getAddress() instanceof Inet6Address) address6=true;
        }
        Set<String> missing = new HashSet<>(expectedRoutes);
        for (RouteInfo route : links.getRoutes()) {
            if (!name.equals(route.getInterface())) continue;
            IpPrefix prefix = route.getDestination();
            missing.remove(prefix.getAddress().getHostAddress() + "/" + prefix.getPrefixLength());
        }
        if (address4 && (!ipv6 || address6) && missing.isEmpty()) {
            interfaceName=name;
            ready.countDown();
        }
    }
    String await(java.util.function.BooleanSupplier cancelled) throws IOException,InterruptedException {
        try {
            long deadline=System.nanoTime()+TimeUnit.SECONDS.toNanos(10);
            while (!ready.await(100,TimeUnit.MILLISECONDS)) {
                if (cancelled.getAsBoolean()) throw new java.util.concurrent.CancellationException(AppLanguage.current(languageContext).getString(R.string.vpn_cancelled));
                if (System.nanoTime()>=deadline) throw new IOException(AppLanguage.current(languageContext).getString(R.string.vpn_route_pending));
            }
            if (cancelled.getAsBoolean()) throw new java.util.concurrent.CancellationException(AppLanguage.current(languageContext).getString(R.string.vpn_cancelled));
        } catch (InterruptedException error) {Thread.currentThread().interrupt();throw error;}
        return interfaceName;
    }
    @Override public void close() {
        try {manager.unregisterNetworkCallback(this);}
        catch (IllegalArgumentException removed) {
            android.util.Log.w("ClashOfRust","VPN readiness callback was already removed",removed);
        }
    }
}
