package mobile

import (
	"errors"
	"net/netip"
	"strings"

	"go.yaml.in/yaml/v3"
	"go4.org/netipx"
)

// RoutePlan returns the positive routes for VpnService, including on Android
// versions without Builder.excludeRoute. An empty plan keeps the default routes.
func RoutePlan(raw string, ipv6 bool) (string, error) {
	if !strings.Contains(raw, "route-exclude-address") {
		return "", nil
	}
	var config struct {
		Tun struct {
			Exclusions []string `yaml:"route-exclude-address"`
		} `yaml:"tun"`
	}
	if err := yaml.Unmarshal([]byte(raw), &config); err != nil {
		return "", errors.New("invalid VPN routing configuration")
	}
	var builder netipx.IPSetBuilder
	builder.AddPrefix(netip.MustParsePrefix("0.0.0.0/0"))
	if ipv6 {
		builder.AddPrefix(netip.MustParsePrefix("::/0"))
	}
	changed := false
	for _, entry := range config.Tun.Exclusions {
		prefix, err := netip.ParsePrefix(entry)
		if err != nil {
			return "", errors.New("invalid VPN route exclusion")
		}
		if prefix.Addr().Is4() || ipv6 {
			builder.RemovePrefix(prefix.Masked())
			changed = true
		}
	}
	if !changed {
		return "", nil
	}
	set, err := builder.IPSet()
	if err != nil {
		return "", err
	}
	if !set.Contains(netip.MustParseAddr("198.18.0.2")) ||
		(ipv6 && !set.Contains(netip.MustParseAddr("fdfe:dcba:9876::2"))) {
		return "", errors.New("VPN route exclusions overlap the VPN DNS server")
	}
	var prefixes []netip.Prefix
	for _, interval := range set.Ranges() {
		prefixes = interval.AppendPrefixes(prefixes)
		if len(prefixes) > 1024 {
			return "", errors.New("VPN route exclusions require more than 1024 routes")
		}
	}
	routes := make([]string, len(prefixes))
	for i, prefix := range prefixes {
		routes[i] = prefix.String()
	}
	return strings.Join(routes, ","), nil
}
