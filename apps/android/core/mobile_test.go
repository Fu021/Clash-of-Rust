package mobile

import (
	"context"
	"encoding/binary"
	"net"
	"net/netip"
	"sync"
	"testing"
	"time"

	"github.com/metacubex/mihomo/component/dialer"
	C "github.com/metacubex/mihomo/constant"
	"golang.org/x/sys/unix"
)

type recordingProtector struct {
	sync.Mutex
	ports map[int]int
}

func (p *recordingProtector) Protect(fd int32) (bool, error) {
	address, err := unix.Getsockname(int(fd))
	if err != nil {
		return false, err
	}
	p.Lock()
	defer p.Unlock()
	if v4, ok := address.(*unix.SockaddrInet4); ok {
		p.ports[v4.Port]++
	}
	return true, nil
}

// A latency test before connecting leaves tunnels to Hysteria2 servers open.
// They must bypass the VPN that starts afterwards.
func TestProtectorCoversSocketsOpenedBeforeTheVPN(t *testing.T) {
	t.Cleanup(func() { SetProtector(nil) })
	SetProtector(nil)
	port := func() (int, func() error) {
		conn, err := dialer.ListenPacket(context.Background(), "udp4", "127.0.0.1:0", netip.AddrPort{})
		if err != nil {
			t.Fatal(err)
		}
		return int(netip.MustParseAddrPort(conn.LocalAddr().String()).Port()), conn.Close
	}
	open, closeOpen := port()
	defer closeOpen()
	for range 300 {
		_, closed := port()
		if err := closed(); err != nil {
			t.Fatal(err)
		}
	}
	if kept := len(unprotected.conns); kept > 128 {
		t.Fatalf("closed sockets are kept: %d", kept)
	}
	first := &recordingProtector{ports: map[int]int{}}
	SetProtector(first)
	if first.ports[open] != 1 {
		t.Fatalf("open socket %d was not protected: %v", open, first.ports)
	}
	later, closeLater := port()
	defer closeLater()
	if len(unprotected.conns) != 0 {
		t.Fatal("a protected socket is still tracked")
	}
	SetProtector(nil)
	second := &recordingProtector{ports: map[int]int{}}
	SetProtector(second)
	if second.ports[open] != 0 || second.ports[later] != 0 {
		t.Fatalf("sockets were protected twice: %v", second.ports)
	}
}

func udpPacket(source, destination netip.AddrPort, payload []byte) []byte {
	packet := make([]byte, 28, 28+len(payload))
	packet[0], packet[8], packet[9] = 0x45, 64, unix.IPPROTO_UDP
	binary.BigEndian.PutUint16(packet[2:], uint16(28+len(payload)))
	copy(packet[12:], source.Addr().AsSlice())
	copy(packet[16:], destination.Addr().AsSlice())
	sum := uint32(0)
	for i := 0; i < 20; i += 2 {
		sum += uint32(binary.BigEndian.Uint16(packet[i:]))
	}
	binary.BigEndian.PutUint16(packet[10:], ^uint16(sum+sum>>16))
	binary.BigEndian.PutUint16(packet[20:], source.Port())
	binary.BigEndian.PutUint16(packet[22:], destination.Port())
	binary.BigEndian.PutUint16(packet[24:], uint16(8+len(payload)))
	return append(packet, payload...)
}

// gVisor writes to the tunnel by descriptor number and does not stop its
// sessions first, so a late reply must not reach whatever was opened next.
func TestLateRepliesOfAClosedTunnelReachNoOtherSocket(t *testing.T) {
	var local netip.Addr
	addresses, _ := net.InterfaceAddrs()
	for _, address := range addresses {
		if prefix, err := netip.ParsePrefix(address.String()); err == nil && prefix.Addr().Is4() && !prefix.Addr().IsLoopback() {
			local = prefix.Addr()
		}
	}
	if !local.IsValid() {
		t.Skip("no local IPv4 address")
	}
	C.SetHomeDir(t.TempDir())
	raw := "mode: direct\nipv6: false\nprofile: {store-selected: false, store-fake-ip: false}\ndns: {enable: true, listen: '', enhanced-mode: fake-ip, nameserver: ['127.0.0.1:1']}\n"
	routes, err := parseApplicationRules(raw)
	if err != nil {
		t.Fatal(err)
	}
	if err := applyConfig(raw, routes); err != nil {
		t.Fatal(err)
	}
	SetProtector(&recordingProtector{ports: map[int]int{}})
	started = true
	t.Cleanup(func() { _ = StopTun(); SetProtector(nil); started = false })
	server, err := net.ListenUDP("udp4", net.UDPAddrFromAddrPort(netip.AddrPortFrom(local, 0)))
	if err != nil {
		t.Fatal(err)
	}
	defer server.Close()
	pair := func() [2]int {
		pair, err := unix.Socketpair(unix.AF_UNIX, unix.SOCK_DGRAM|unix.SOCK_NONBLOCK|unix.SOCK_CLOEXEC, 0)
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { unix.Close(pair[0]); unix.Close(pair[1]) })
		return pair
	}
	device := pair()
	if err := StartTun(int32(device[0]), false); err != nil {
		t.Fatal(err)
	}
	target := netip.AddrPortFrom(local, uint16(server.LocalAddr().(*net.UDPAddr).Port))
	if _, err := unix.Write(device[1], udpPacket(netip.MustParseAddrPort("198.18.0.1:5000"), target, []byte("ask"))); err != nil {
		t.Fatal(err)
	}
	buffer := make([]byte, 2048)
	_ = server.SetReadDeadline(time.Now().Add(5 * time.Second))
	_, client, err := server.ReadFromUDP(buffer)
	if err != nil {
		t.Fatal(err)
	}
	reply := func(fd int, wait time.Duration) int {
		if _, err := server.WriteToUDP([]byte("answer"), client); err != nil {
			t.Fatal(err)
		}
		for deadline := time.Now().Add(wait); time.Now().Before(deadline); time.Sleep(time.Millisecond) {
			if n, err := unix.Read(fd, buffer); err == nil {
				return n
			}
		}
		return 0
	}
	if reply(device[1], 5*time.Second) == 0 {
		t.Fatal("the running tunnel did not carry a reply")
	}
	if err := StopTun(); err != nil {
		t.Fatal(err)
	}
	unrelated := pair()
	for range 64 { // Occupy every number the tunnel may have released.
		fd, err := unix.Dup(unrelated[0])
		if err != nil {
			t.Fatal(err)
		}
		defer unix.Close(fd)
	}
	if n := reply(unrelated[1], time.Second); n != 0 {
		t.Fatalf("an unrelated socket received %d bytes: % x", n, buffer[:n])
	}
}

// Another core takes over the same ports, and the bundled one may come back.
func TestStopReleasesThePortsAndStartWorksAgain(t *testing.T) {
	free := func() string {
		listener, err := net.Listen("tcp4", "127.0.0.1:0")
		if err != nil {
			t.Fatal(err)
		}
		defer listener.Close()
		return listener.Addr().String()
	}
	mixed, controller := free(), free()
	raw := "mixed-port: " + mixed[len("127.0.0.1:"):] + "\nexternal-controller: " + controller +
		"\nsecret: test\nmode: direct\nipv6: false\nprofile: {store-selected: false}\ndns: {enable: false}\n"
	await := func(address string, open bool) {
		t.Helper()
		for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); time.Sleep(10 * time.Millisecond) {
			conn, err := net.Dial("tcp4", address)
			if err == nil {
				conn.Close()
			}
			if (err == nil) == open {
				return
			}
		}
		t.Fatalf("%s: expected open=%t", address, open)
	}
	home := t.TempDir()
	t.Cleanup(func() { _ = Stop() })
	for range 2 {
		if err := Start(home, raw); err != nil {
			t.Fatal(err)
		}
		await(mixed, true)
		await(controller, true)
		if err := Stop(); err != nil {
			t.Fatal(err)
		}
		await(mixed, false)
		await(controller, false)
		if err := Reload(raw); err == nil {
			t.Fatal("a stopped core accepted a configuration")
		}
	}
}
