// Android host adapter for the unmodified, pinned GPL-3.0 mihomo module.
package mobile

import (
	"errors"
	"fmt"
	"net/netip"
	"slices"
	"sync"
	"sync/atomic"
	"syscall"

	"github.com/metacubex/mihomo/component/dialer"
	"github.com/metacubex/mihomo/component/process"
	C "github.com/metacubex/mihomo/constant"
	LC "github.com/metacubex/mihomo/listener/config"
	"github.com/metacubex/mihomo/listener/sing_tun"
	"github.com/metacubex/mihomo/tunnel"
	"github.com/metacubex/mihomo/tunnel/statistic"
	"golang.org/x/sys/unix"
)

// An error-returning callback also clears exceptions raised by the Java host.
type Protector interface {
	Protect(fd int32) (bool, error)
}
type protectorHolder struct{ value Protector }

var (
	lifecycle          sync.Mutex
	allowed            atomic.Pointer[protectorHolder]
	unprotected        unprotectedSockets
	protectionAttempts atomic.Uint64
	protectionFailures atomic.Uint64
	tun                *sing_tun.Listener
	started            bool
)

func (p *protectorHolder) protect(conn syscall.RawConn) error {
	protectionAttempts.Add(1)
	var protectErr error
	if err := conn.Control(func(fd uintptr) {
		ok, err := p.value.Protect(int32(fd))
		if err != nil {
			protectErr = err
		} else if !ok {
			protectErr = errors.New("Android rejected socket protection")
		}
	}); err != nil {
		protectionFailures.Add(1)
		return err
	}
	if protectErr != nil {
		protectionFailures.Add(1)
	}
	return protectErr
}

// Sockets opened while no VPN is running. A latency test leaves the tunnel to a
// Hysteria2 or TUIC server open, and once the VPN starts, an unprotected tunnel
// is routed into the VPN itself and stays dead until it times out.
type unprotectedSockets struct {
	sync.Mutex
	conns []syscall.RawConn
	prune int
}

// add returns the protector instead if one was installed in the meantime.
func (s *unprotectedSockets) add(conn syscall.RawConn) *protectorHolder {
	s.Lock()
	defer s.Unlock()
	if p := allowed.Load(); p != nil {
		return p
	}
	if len(s.conns) >= max(s.prune, 64) {
		s.conns = slices.DeleteFunc(s.conns, func(conn syscall.RawConn) bool {
			return conn.Control(func(uintptr) {}) != nil // Closed.
		})
		s.prune = 2 * len(s.conns)
	}
	s.conns = append(s.conns, conn)
	return nil
}

func (s *unprotectedSockets) install(p *protectorHolder) {
	s.Lock()
	allowed.Store(p)
	conns := s.conns
	s.conns, s.prune = nil, 0
	s.Unlock()
	for _, conn := range conns {
		if conn.Control(func(uintptr) {}) == nil {
			_ = p.protect(conn)
		}
	}
}

func init() {
	process.DefaultPackageNameResolver = applicationPackage
	// Installed once: replacing the global hook during active dials would race.
	dialer.DefaultSocketHook = func(network, address string, conn syscall.RawConn) error {
		p := allowed.Load()
		if p == nil {
			if p = unprotected.add(conn); p == nil {
				return nil
			}
		}
		return p.protect(conn)
	}
}

func Start(home, raw string) error {
	lifecycle.Lock()
	defer lifecycle.Unlock()
	if started {
		return errors.New("core is already running")
	}
	C.SetHomeDir(home)
	routes, err := parseApplicationRules(raw)
	if err != nil {
		return err
	}
	if err := applyConfig(raw, routes); err != nil {
		return err
	}
	routes.proxies = tunnel.Proxies()
	applicationRoutes.Store(routes)
	started = true
	return nil
}

func Reload(raw string) error {
	lifecycle.Lock()
	defer lifecycle.Unlock()
	if !started {
		return errors.New("core is not running")
	}
	// Rebind the controller if its port changes. The Android TUN is owned separately.
	routes, err := parseApplicationRules(raw)
	if err != nil {
		return err
	}
	if err := applyConfig(raw, routes); err != nil {
		return err
	}
	routes.proxies = tunnel.Proxies()
	applicationRoutes.Store(routes)
	return nil
}

// Stop releases the ports, connections and Tailscale so that another core can
// take over. The module has no shutdown of its own; Start works again later.
func Stop() error {
	lifecycle.Lock()
	defer lifecycle.Unlock()
	if !started {
		return nil
	}
	if tun != nil {
		_ = tun.Close()
		tun, watch = nil, nil
	}
	routes := &resolvedApplicationRules{owners: make(map[uint32]applicationRule)}
	// Start must work again even if this fails.
	started = false
	if err := applyConfig("mode: direct\nlog-level: silent\nipv6: false\ndns: {enable: false}\n", routes); err != nil {
		return err
	}
	applicationRoutes.Store(routes)
	statistic.DefaultManager.Range(func(connection statistic.Tracker) bool {
		_ = connection.Close()
		return true
	})
	return nil
}

func SetProtector(value Protector) {
	if value == nil {
		allowed.Store(nil)
	} else {
		unprotected.install(&protectorHolder{value})
	}
}

func SocketDiagnostics() string {
	return fmt.Sprintf(`{"required":%t,"attempts":%d,"failures":%d}`,
		allowed.Load() != nil, protectionAttempts.Load(), protectionFailures.Load())
}

var tunnels int

// gVisor still writes late replies to the number of a closed tunnel. Numbers
// this high are never given to other files, and each tunnel gets a new one.
func tunnelDescriptor(fd int) (int, error) {
	base, limit := 4096, unix.Rlimit{}
	if err := unix.Getrlimit(unix.RLIMIT_NOFILE, &limit); err == nil && limit.Cur < 8192 {
		base = int(limit.Cur) / 2
	}
	tunnels++
	return unix.FcntlInt(uintptr(fd), unix.F_DUPFD_CLOEXEC, base+tunnels%(base/2))
}

// Java owns the original descriptor. sing_tun owns only this duplicate.
func StartTun(fd int32, ipv6 bool) error {
	lifecycle.Lock()
	defer lifecycle.Unlock()
	if !started || allowed.Load() == nil {
		return errors.New("core or socket protector is not ready")
	}
	if tun != nil {
		return errors.New("VPN tunnel already exists")
	}
	copyFD, err := tunnelDescriptor(int(fd))
	if err != nil {
		return err
	}
	v6 := []netip.Prefix{}
	if ipv6 {
		v6 = append(v6, netip.MustParsePrefix("fdfe:dcba:9876::1/126"))
	}
	options := LC.Tun{
		Enable: true, Device: "ClashOfRust", Stack: C.TunGvisor,
		AutoRoute: false, AutoDetectInterface: false, MTU: 1500,
		Inet4Address: []netip.Prefix{netip.MustParsePrefix("198.18.0.1/30")},
		Inet6Address: v6, DNSHijack: []string{"0.0.0.0:53", "[::]:53"},
		FileDescriptor: copyFD,
	}
	before := eventDescriptors()
	// Fixed valid options reach tunNew, which takes ownership of copyFD.
	listener, err := sing_tun.New(options, tailscaleTunnel{tunnel.Tunnel})
	if err != nil {
		return fmt.Errorf("Android TUN: %w", err)
	}
	tun, watch = listener, watchReader(copyFD, before)
	return nil
}

func StopTun() error {
	lifecycle.Lock()
	defer lifecycle.Unlock()
	if tun == nil {
		return nil
	}
	err := tun.Close()
	tun, watch = nil, nil
	return err
}
