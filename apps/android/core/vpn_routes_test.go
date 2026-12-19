package mobile

import (
	"fmt"
	"net/netip"
	"strings"
	"testing"
)

func TestRoutePlanBoundsExpansion(t *testing.T) {
	var exclusions []string
	for i := 0; i < 12; i++ {
		exclusions = append(exclusions, fmt.Sprintf("'2001:%x::1/128'", i))
	}
	raw := "tun: {route-exclude-address: [" + strings.Join(exclusions, ",") + "]}"
	if _, err := RoutePlan(raw, true); err == nil || !strings.Contains(err.Error(), "1024") {
		t.Fatalf("unexpected result for large plan: %v", err)
	}
}

func TestRoutePlan(t *testing.T) {
	for _, raw := range []string{"tun: {enable: false}", "tun: {route-exclude-address: []}", "tun: {route-exclude-address: ['2001:db8::/32']}"} {
		if plan, err := RoutePlan(raw, false); err != nil || plan != "" {
			t.Fatalf("expected default IPv4 routing, got %q, %v", plan, err)
		}
	}
	for _, ipv6 := range []bool{false, true} {
		plan, err := RoutePlan("tun: {route-exclude-address: ['192.0.2.1/24', '192.0.2.0/25', '2001:db8::/32']}", ipv6)
		if err != nil {
			t.Fatal(err)
		}
		for addr, want := range map[string]bool{
			"192.0.2.0": false, "192.0.2.255": false, "192.0.1.255": true, "192.0.3.0": true,
			"198.18.0.2": true, "2001:db8::1": false, "2001:db9::1": ipv6, "fdfe:dcba:9876::2": ipv6,
		} {
			got := false
			for _, route := range strings.Split(plan, ",") {
				prefix := netip.MustParsePrefix(route)
				if !ipv6 && prefix.Addr().Is6() {
					t.Fatal("unexpected IPv6 route")
				}
				got = got || prefix.Contains(netip.MustParseAddr(addr))
			}
			if got != want {
				t.Errorf("IPv6 %v: route to %s = %v, want %v", ipv6, addr, got, want)
			}
		}
	}
	for _, invalid := range []string{"invalid", "0.0.0.0/0", "198.18.0.2/32", "fdfe:dcba:9876::/64"} {
		if _, err := RoutePlan("tun: {route-exclude-address: ['"+invalid+"']}", true); err == nil {
			t.Errorf("accepted %q", invalid)
		}
	}
}
