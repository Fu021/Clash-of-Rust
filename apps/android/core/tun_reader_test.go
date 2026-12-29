package mobile

import (
	"strings"
	"testing"
	"time"

	"github.com/metacubex/gvisor/pkg/tcpip"
	"github.com/metacubex/gvisor/pkg/tcpip/link/fdbased"
	"github.com/metacubex/gvisor/pkg/tcpip/stack"
	"golang.org/x/sys/unix"
)

type discardPackets struct{}

func (discardPackets) DeliverNetworkPacket(tcpip.NetworkProtocolNumber, *stack.PacketBuffer) {}
func (discardPackets) DeliverLinkPacket(tcpip.NetworkProtocolNumber, *stack.PacketBuffer)    {}

func checks(w *readerWatch, count int) string {
	for range count {
		if exit := w.check(); exit != "" {
			return exit
		}
	}
	return ""
}

func TestReaderExitIsReportedOnlyAfterTheReaderEnds(t *testing.T) {
	pair, err := unix.Socketpair(unix.AF_UNIX, unix.SOCK_DGRAM|unix.SOCK_NONBLOCK, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer unix.Close(pair[0])
	defer unix.Close(pair[1])
	before := eventDescriptors()
	endpoint, err := fdbased.New(&fdbased.Options{FDs: []int{pair[0]}, MTU: 1500})
	if err != nil {
		t.Fatal(err)
	}
	w := watchReader(pair[0], before)
	if len(w.stops) != 1 {
		t.Fatalf("stop signals: %v", w.stops)
	}
	endpoint.Attach(discardPackets{})
	for deadline := time.Now().Add(5 * time.Second); !readerRunning(); {
		if time.Now().After(deadline) {
			t.Fatal("a running gVisor reader was not recognized")
		}
		time.Sleep(time.Millisecond)
	}
	// A second descriptor stays readable while the real reader is still alive.
	busy, err := unix.Eventfd(1, unix.EFD_NONBLOCK)
	if err != nil {
		t.Fatal(err)
	}
	defer unix.Close(busy)
	if exit := checks(&readerWatch{fd: busy}, 4*stalledChecks); exit != "" {
		t.Fatalf("a running reader was reported as ended: %s", exit)
	}

	endpoint.Attach(nil)
	if exit := checks(w, 4*stalledChecks); exit != "" {
		t.Fatalf("an idle tunnel was reported: %s", exit)
	}
	if _, err := unix.Write(pair[1], []byte{0x45}); err != nil {
		t.Fatal(err)
	}
	if exit := checks(w, stalledChecks-1); exit != "" {
		t.Fatalf("reported before the reader had time to continue: %s", exit)
	}
	exit := checks(w, 2)
	if !strings.HasPrefix(exit, "poll=0x1 read=ok ") || !strings.HasSuffix(exit, " stop=1") {
		t.Fatalf("missing cause: %q", exit)
	}
}
