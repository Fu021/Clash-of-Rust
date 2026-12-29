package mobile

import (
	"context"
	"encoding/json"
	"errors"
	"net"
	"net/netip"
	"reflect"
	"strings"
	"sync/atomic"
	"time"
	"unsafe"

	"github.com/metacubex/mihomo/adapter"
	"github.com/metacubex/mihomo/adapter/outbound"
	"github.com/metacubex/mihomo/config"
	C "github.com/metacubex/mihomo/constant"
	P "github.com/metacubex/mihomo/constant/provider"
	"github.com/metacubex/mihomo/dns"
	"github.com/metacubex/mihomo/hub"
	"github.com/metacubex/mihomo/hub/executor"
	"github.com/metacubex/mihomo/tunnel"
	"github.com/metacubex/tailscale/client/local"
	"github.com/metacubex/tailscale/ipn"
	"github.com/metacubex/tailscale/ipn/ipnstate"
	"github.com/metacubex/tailscale/tsnet"
	"github.com/metacubex/tailscale/util/dnsname"
)

const (
	tailscaleNode = "cor-tailscale"
	// Keep the app identity separate from the default directory of YAML outbounds.
	tailscaleState = "cor-tailscale"
	tailscaleNames = ".ts.net"
	// How long the login button waits for the control server's address.
	tailscaleLoginWait = 12 * time.Second
)

var (
	tailscaleNetworks = []netip.Prefix{
		netip.MustParsePrefix("100.64.0.0/10"),
		netip.MustParsePrefix("fd7a:115c:a1e0::/48"),
	}
	tailscale     atomic.Pointer[tailscaleInstance]
	tailscaleHost atomic.Pointer[string]
	// Empty means Tailscale's own control server. Only tests replace it.
	tailscaleControl string
)

// The core rebuilds every outbound in its YAML on each reload, and two Tailscale
// instances sharing one identity interrupt each other. This instance is therefore
// added to the parsed configuration instead, which also keeps it out of the
// profile's proxy groups.
type tailscaleInstance struct {
	host    string
	proxy   C.Proxy
	node    *outbound.Tailscale
	server  *tsnet.Server
	started atomic.Bool
	udp     atomic.Bool
	failure atomic.Pointer[string]
}

// SetDeviceName names this phone in the Tailscale device list.
func SetDeviceName(value string) {
	if name := dnsname.SanitizeHostname(value); name != "" {
		tailscaleHost.Store(&name)
	}
}

func newTailscale() (*tailscaleInstance, error) {
	host := "clash-of-rust"
	if name := tailscaleHost.Load(); name != nil {
		host = *name
	}
	node, err := outbound.NewTailscale(outbound.TailscaleOption{
		Name: tailscaleNode, Hostname: host, ControlURL: tailscaleControl,
		StateDir: tailscaleState, UDP: true,
	})
	if err != nil {
		return nil, err
	}
	server, err := tailscaleField[*tsnet.Server](node, "server")
	if err != nil || server == nil {
		_ = node.Close()
		return nil, errors.New("the core's Tailscale server is unavailable")
	}
	return &tailscaleInstance{host: host, proxy: adapter.NewProxy(node), node: node, server: server}, nil
}

// The core keeps its Tailscale server private, but only that server can report
// the login address and sign out. The core version is pinned, and a test fails
// if a field is renamed.
func tailscaleField[T any](node *outbound.Tailscale, name string) (value T, err error) {
	field := reflect.ValueOf(node).Elem().FieldByName(name)
	if !field.CanAddr() || field.Type() != reflect.TypeFor[T]() {
		return value, errors.New("the core's Tailscale interface has changed")
	}
	// SAFETY: node is a live, non-nil Go allocation. Read only an addressable
	// field of exactly T (including its alignment), without retaining the
	// pointer. server is immutable after construction, and startErr is read
	// only after DialContext has synchronized with the outbound's startOnce.
	return *(*T)(unsafe.Pointer(field.UnsafeAddr())), nil
}

// The outbound otherwise starts with the first connection to another device,
// which is too late to show the login address.
func (t *tailscaleInstance) start() {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	// Starting ignores the context; only waiting for the connection obeys it.
	conn, _ := t.node.DialContext(ctx, &C.Metadata{
		NetWork: C.TCP, DstIP: tailscaleNetworks[0].Addr(), DstPort: 53,
	})
	if conn != nil {
		_ = conn.Close()
	}
	failure, err := tailscaleField[error](t.node, "startErr")
	if err == nil {
		err = failure
	}
	if err != nil {
		text := err.Error()
		t.failure.Store(&text)
		return
	}
	t.started.Store(true)
}

func inTailscale(address netip.Addr) bool {
	address = address.Unmap()
	for _, network := range tailscaleNetworks {
		if network.Contains(address) {
			return true
		}
	}
	return false
}

func isTailscaleName(domain string) bool {
	return strings.HasSuffix(strings.ToLower(strings.TrimSuffix(domain, ".")), tailscaleNames)
}

type tailscaleOptions struct {
	UDP bool `yaml:"udp"`
}

type tailscaleRule struct{ udp bool }

func (tailscaleRule) RuleType() C.RuleType    { return C.IPCIDR }
func (tailscaleRule) Adapter() string         { return tailscaleNode }
func (tailscaleRule) Payload() string         { return tailscaleNetworks[0].String() }
func (tailscaleRule) ProviderNames() []string { return nil }
func (r tailscaleRule) Match(metadata *C.Metadata, helper C.RuleMatchHelper) (bool, string) {
	// Names under ts.net may also be public Funnel sites, so the address decides.
	if isTailscaleName(metadata.Host) && helper.ResolveIP != nil {
		helper.ResolveIP()
	}
	if !inTailscale(metadata.DstIP) {
		return false, ""
	}
	// LAN clients must never inherit the phone's private network access.
	if metadata.InName == lanListener || (metadata.NetWork == C.UDP && !r.udp) {
		return true, "REJECT"
	}
	// applicationPackage also rejects a missing target or unsupported UDP.
	if helper.FindProcess != nil {
		helper.FindProcess()
	}
	if strings.HasPrefix(metadata.Process, "cor-reject:") {
		return true, "REJECT"
	}
	return true, tailscaleNode
}

type tailscaleDomains struct{}

func (tailscaleDomains) MatchDomain(domain string) bool { return isTailscaleName(domain) }

func (t *tailscaleInstance) install(cfg *config.Config, udp bool) {
	cfg.Proxies[tailscaleNode] = t.proxy
	cfg.Rules = append([]C.Rule{tailscaleRule{udp: udp}}, cfg.Rules...)
	cfg.DNS.NameServerPolicy = append([]dns.Policy{{
		Matcher:     tailscaleDomains{},
		NameServers: []dns.NameServer{{Net: "tailscale", Addr: tailscaleNode}},
	}}, cfg.DNS.NameServerPolicy...)
}

func applyConfig(raw string, routes *resolvedApplicationRules) error {
	cfg, err := executor.ParseWithBytes([]byte(raw))
	if err != nil {
		return err
	}
	if routes.tailscale != nil && cfg.Proxies[tailscaleNode] != nil {
		return errors.New("proxy name cor-tailscale is reserved while Tailscale is enabled")
	}
	previous := tailscale.Load()
	next := previous
	if routes.tailscale == nil {
		next = nil
	} else if next == nil || next.failure.Load() != nil {
		if previous != nil {
			// Both instances use the same state directory.
			_ = previous.node.Close()
		}
		if next, err = newTailscale(); err != nil {
			return err
		}
	}
	if next != nil {
		next.install(cfg, routes.tailscale.UDP)
	}
	if next == nil {
		tailscale.Store(nil)
	}
	hub.ApplyConfig(cfg)
	if next != nil {
		next.udp.Store(routes.tailscale.UDP)
	}
	tailscale.Store(next)
	if next != previous {
		if next != nil {
			go next.start()
		} else {
			_ = previous.node.Close()
		}
	}
	return nil
}

// Direct and global mode skip the rules, but connections from this phone to its
// own Tailscale devices have no other way out.
type coreTunnel interface {
	C.Tunnel
	P.Tunnel
}
type tailscaleTunnel struct{ coreTunnel }

func (t tailscaleTunnel) HandleTCPConn(conn net.Conn, metadata *C.Metadata) {
	routeTailscale(metadata)
	t.coreTunnel.HandleTCPConn(conn, metadata)
}

func (t tailscaleTunnel) HandleUDPPacket(packet C.UDPPacket, metadata *C.Metadata) {
	routeTailscale(metadata)
	t.coreTunnel.HandleUDPPacket(packet, metadata)
}

func routeTailscale(metadata *C.Metadata) {
	current := tailscale.Load()
	if current != nil && inTailscale(metadata.DstIP) && tunnel.Mode() != tunnel.Rule {
		metadata.SpecialProxy = tailscaleNode
		if metadata.NetWork == C.UDP && !current.udp.Load() {
			metadata.SpecialProxy = "REJECT"
		}
	}
}

type tailscaleStatus struct {
	State   string `json:"state"`
	Name    string `json:"name,omitempty"`
	Address string `json:"address,omitempty"`
	Tailnet string `json:"tailnet,omitempty"`
	Error   string `json:"error,omitempty"`
}

func (t *tailscaleInstance) query(ctx context.Context) (*ipnstate.Status, error) {
	client, err := t.server.LocalClient()
	if err != nil {
		return nil, err
	}
	return client.StatusWithoutPeers(ctx)
}

func (t *tailscaleInstance) status() tailscaleStatus {
	if failure := t.failure.Load(); failure != nil {
		return tailscaleStatus{State: "failed", Error: *failure}
	}
	if !t.started.Load() {
		return tailscaleStatus{State: "starting"}
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	current, err := t.query(ctx)
	if err != nil {
		return tailscaleStatus{State: "starting"}
	}
	var result tailscaleStatus
	switch current.BackendState {
	case ipn.Running.String():
		result.State = "connected"
	case ipn.NeedsLogin.String(), ipn.Stopped.String():
		return tailscaleStatus{State: "login"}
	case ipn.NeedsMachineAuth.String():
		result.State = "approval"
	default:
		result.State = "starting"
	}
	for _, address := range current.TailscaleIPs {
		if address.Is4() {
			result.Address = address.String()
		}
	}
	if current.Self != nil {
		result.Name = strings.TrimSuffix(current.Self.DNSName, ".")
	}
	if current.CurrentTailnet != nil {
		result.Tailnet = current.CurrentTailnet.Name
	}
	return result
}

// TailscaleStatus describes the connection as JSON. The state is "off" when the
// running configuration does not use Tailscale.
func TailscaleStatus() string {
	status := tailscaleStatus{State: "off"}
	if current := tailscale.Load(); current != nil {
		status = current.status()
	}
	value, _ := json.Marshal(status)
	return string(value)
}

// TailscaleLogin returns the address where the user signs in, or an empty string
// if the phone turned out to be signed in already.
func TailscaleLogin() (string, error) {
	current := tailscale.Load()
	if current == nil || !current.started.Load() {
		return "", errors.New("Tailscale has not started yet")
	}
	ctx, cancel := context.WithTimeout(context.Background(), tailscaleLoginWait)
	defer cancel()
	client, err := current.server.LocalClient()
	if err != nil {
		return "", err
	}
	if err := client.StartLoginInteractive(ctx); err != nil {
		return "", err
	}
	for {
		status, err := current.query(ctx)
		if err != nil {
			return "", errors.New("the Tailscale login server did not answer")
		}
		if status.BackendState == ipn.Running.String() {
			return "", nil
		}
		if status.AuthURL != "" {
			return status.AuthURL, nil
		}
		select {
		case <-ctx.Done():
			return "", errors.New("the Tailscale login server did not answer")
		case <-time.After(200 * time.Millisecond):
		}
	}
}

// TailscaleLogout removes this phone from the account.
func TailscaleLogout() error {
	current := tailscale.Load()
	if current == nil || !current.started.Load() {
		return errors.New("Tailscale has not started yet")
	}
	ctx, cancel := context.WithTimeout(context.Background(), tailscaleLoginWait)
	defer cancel()
	client, err := current.server.LocalClient()
	if err != nil {
		return err
	}
	err = client.Logout(ctx)
	// Signing out also stops the server and drops its preferences, even when the
	// control server could not be reached. Starting it again offers another login
	// in the first case and restores the connection in the second.
	return errors.Join(err, current.resume(client))
}

func (t *tailscaleInstance) resume(client *local.Client) error {
	ctx, cancel := context.WithTimeout(context.Background(), tailscaleLoginWait)
	defer cancel()
	prefs := ipn.NewPrefs()
	prefs.Hostname = t.host
	prefs.ControlURL = tailscaleControl
	if prefs.ControlURL == "" {
		prefs.ControlURL = ipn.DefaultControlURL
	}
	prefs.WantRunning = true
	return client.Start(ctx, ipn.Options{UpdatePrefs: prefs})
}

// NetworkChanged tells Tailscale to find a new path to its peers. On Android it
// checks by itself only every ten minutes.
func NetworkChanged() {
	current := tailscale.Load()
	if current == nil || !current.started.Load() {
		return
	}
	if system := current.server.Sys(); system != nil {
		if monitor, ok := system.NetMon.GetOK(); ok {
			monitor.InjectEvent()
		}
	}
}
