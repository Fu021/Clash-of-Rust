package mobile

import (
	"encoding/json"
	"net/netip"
	"strings"
	"sync"
	"testing"
	"time"

	C "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/tunnel"
)

func tailscaleConfig(enabled bool) string {
	raw := `
mode: rule
ipv6: false
profile: {store-selected: false, store-fake-ip: false}
dns: {enable: true, listen: '', enhanced-mode: fake-ip, nameserver: ['127.0.0.1:1']}
proxy-groups:
  - {name: Everything, type: select, include-all: true, proxies: [DIRECT]}
rules:
  - IP-CIDR,100.64.0.0/10,REJECT,no-resolve
  - MATCH,REJECT
`
	if enabled {
		raw += "cor-tailscale: {udp: true}\n"
	}
	return raw
}

func reportedTailscale(t *testing.T) tailscaleStatus {
	t.Helper()
	var status tailscaleStatus
	if err := json.Unmarshal([]byte(TailscaleStatus()), &status); err != nil {
		t.Fatal(err)
	}
	return status
}

func TestTailscaleKeepsOneInstanceAcrossReloads(t *testing.T) {
	C.SetHomeDir(t.TempDir())
	tailscaleControl = "http://127.0.0.1:1"
	apply := func(enabled bool) {
		t.Helper()
		raw := tailscaleConfig(enabled)
		routes, err := parseApplicationRules(raw)
		if err != nil {
			t.Fatal(err)
		}
		if err := applyConfig(raw, routes); err != nil {
			t.Fatal(err)
		}
	}
	apply(false)
	if status := reportedTailscale(t); status.State != "off" || tunnel.Proxies()[tailscaleNode] != nil {
		t.Fatalf("Tailscale is present before it is enabled: %+v", status)
	}
	apply(true)
	defer apply(false)
	first := tunnel.Proxies()[tailscaleNode]
	if first == nil || first.Type() != C.Tailscale || !first.SupportUDP() {
		t.Fatalf("missing Tailscale outbound: %v", first)
	}
	deadline := time.Now().Add(20 * time.Second)
	// Starting tsnet and observing the first backend state are asynchronous.
	for {
		status := reportedTailscale(t)
		if status.State == "login" {
			break
		}
		if status.State != "starting" || time.Now().After(deadline) {
			t.Fatalf("a new phone must ask for a login: %+v", status)
		}
		time.Sleep(20 * time.Millisecond)
	}
	apply(true)
	if tunnel.Proxies()[tailscaleNode] != first {
		t.Fatal("reloading replaced the running Tailscale instance")
	}
	for _, name := range []string{"GLOBAL", "Everything"} {
		value, err := json.Marshal(tunnel.Proxies()[name])
		if err != nil {
			t.Fatal(err)
		}
		var group struct{ All []string }
		if err := json.Unmarshal(value, &group); err != nil {
			t.Fatal(err)
		}
		if len(group.All) == 0 {
			t.Fatalf("%s lists no proxies", name)
		}
		for _, member := range group.All {
			if member == tailscaleNode {
				t.Fatalf("%s offers the Tailscale outbound", name)
			}
		}
	}
	rules := tunnel.Rules()
	if len(rules) != 3 || rules[0].Adapter() != tailscaleNode || rules[1].Adapter() != "REJECT" {
		t.Fatalf("unexpected rule order: %v", rules)
	}
	raw := strings.Replace(tailscaleConfig(true), "udp: true", "udp: false", 1)
	routes, err := parseApplicationRules(raw)
	if err != nil {
		t.Fatal(err)
	}
	if err := applyConfig(raw, routes); err != nil {
		t.Fatal(err)
	}
	if tunnel.Proxies()[tailscaleNode] != first {
		t.Fatal("changing UDP replaced the running instance")
	}
	for _, network := range []C.NetWork{C.TCP, C.UDP} {
		meta := &C.Metadata{NetWork: network, DstIP: netip.MustParseAddr("100.65.0.2")}
		want := tailscaleNode
		if network == C.UDP {
			want = "REJECT"
		}
		matched, target := tunnel.Rules()[0].Match(meta, C.RuleMatchHelper{})
		if !matched || target != want {
			t.Errorf("rule mode %v: got %s, want %s", network, target, want)
		}
		for _, mode := range []tunnel.TunnelMode{tunnel.Direct, tunnel.Global} {
			tunnel.SetMode(mode)
			meta.SpecialProxy = ""
			routeTailscale(meta)
			if meta.SpecialProxy != want {
				t.Errorf("%v %v: got %s, want %s", mode, network, meta.SpecialProxy, want)
			}
		}
		tunnel.SetMode(tunnel.Rule)
	}
	apply(false)
	if status := reportedTailscale(t); status.State != "off" || tunnel.Proxies()[tailscaleNode] != nil {
		t.Fatalf("Tailscale is still present after it was disabled: %+v", status)
	}
}

func TestTailscaleTakesOnlyItsOwnAddresses(t *testing.T) {
	resolved := map[string]string{
		"nas.example.ts.net":    "100.101.102.103",
		"funnel.example.ts.net": "203.0.113.7",
	}
	for _, item := range []struct {
		host, address string
		want          bool
	}{
		{"", "100.64.0.1", true},
		{"", "fd7a:115c:a1e0::5", true},
		{"", "::ffff:100.100.1.1", true},
		{"", "100.128.0.1", false},
		{"", "192.168.1.2", false},
		{"nas.example.ts.net", "", true},
		{"funnel.example.ts.net", "", false},
		{"example.com", "", false},
	} {
		metadata := &C.Metadata{Host: item.host}
		if item.address != "" {
			metadata.DstIP = netip.MustParseAddr(item.address)
		}
		lookups := 0
		matched, _ := tailscaleRule{}.Match(metadata, C.RuleMatchHelper{ResolveIP: func() {
			lookups++
			metadata.DstIP = netip.MustParseAddr(resolved[metadata.Host])
		}})
		if matched != item.want {
			t.Errorf("%+v matched %v", item, matched)
		}
		if (lookups == 1) != isTailscaleName(item.host) {
			t.Errorf("%+v resolved %d times", item, lookups)
		}
	}
	for domain, want := range map[string]bool{
		"nas.example.ts.net.": true, "NAS.Example.TS.net": true,
		"ts.net.example.com": false, "notts.net": false,
	} {
		if (tailscaleDomains{}).MatchDomain(domain) != want {
			t.Errorf("%s: want %v", domain, want)
		}
	}
}

func TestTailscaleCallsOverlapReloads(t *testing.T) {
	C.SetHomeDir(t.TempDir())
	tailscaleControl = "http://127.0.0.1:1"
	stop := make(chan struct{})
	var calls sync.WaitGroup
	for _, call := range []func(){
		func() { TailscaleStatus() },
		func() { _ = TailscaleLogout() },
		NetworkChanged,
	} {
		calls.Go(func() {
			for {
				select {
				case <-stop:
					return
				default:
					call()
				}
			}
		})
	}
	for index := range 12 {
		enabled := index%3 != 2
		raw := tailscaleConfig(enabled)
		routes, err := parseApplicationRules(raw)
		if err != nil {
			t.Fatal(err)
		}
		if err := applyConfig(raw, routes); err != nil {
			t.Error(err)
		}
		time.Sleep(20 * time.Millisecond)
	}
	close(stop)
	calls.Wait()
	if status := reportedTailscale(t); status.State != "off" {
		t.Errorf("Tailscale is still present: %+v", status)
	}
}

func TestTailscaleRespectsPrivateAccess(t *testing.T) {
	for _, test := range []struct{ listener, process, want string }{
		{lanListener, "", "REJECT"},
		{"", "cor-reject:org.example.blocked", "REJECT"},
		{"", "org.example.allowed", tailscaleNode},
	} {
		metadata := &C.Metadata{InName: test.listener, DstIP: netip.MustParseAddr("100.65.0.2")}
		matched, target := tailscaleRule{}.Match(metadata, C.RuleMatchHelper{FindProcess: func() {
			metadata.Process = test.process
		}})
		if !matched || target != test.want {
			t.Errorf("%+v matched=%v target=%s", test, matched, target)
		}
	}
}

func TestTailscaleDoesNotReplaceProfileProxy(t *testing.T) {
	raw := tailscaleConfig(true) + "proxies: [{name: cor-tailscale, type: direct}]\n"
	err := applyConfig(raw, &resolvedApplicationRules{tailscale: &tailscaleOptions{UDP: true}})
	if err == nil || !strings.Contains(err.Error(), "reserved") {
		t.Fatalf("expected a reserved name error, got %v", err)
	}
}
