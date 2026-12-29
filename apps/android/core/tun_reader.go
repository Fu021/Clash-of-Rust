package mobile

import (
	"bytes"
	"fmt"
	"os"
	"runtime/pprof"
	"strings"

	"golang.org/x/sys/unix"
)

// gVisor ends its packet reader on the first read error or stop signal and
// reports nothing, so a VPN can stay connected without carrying any traffic.
type readerWatch struct {
	fd      int
	stops   []string // Stop signals created with this tunnel.
	read    string
	stalled int
}

const stalledChecks = 3

var watch *readerWatch

// TunReaderExit is called once a second. It returns an empty string unless the
// packet reader of the current tunnel has ended, otherwise what is known about
// the cause, without addresses or names.
func TunReaderExit() string {
	if !lifecycle.TryLock() {
		return ""
	}
	defer lifecycle.Unlock()
	if tun == nil || watch == nil {
		return ""
	}
	return watch.check()
}

func (w *readerWatch) check() string {
	poll := []unix.PollFd{{Fd: int32(w.fd), Events: unix.POLLIN}}
	if ready, err := unix.Ppoll(poll, &unix.Timespec{}, nil); err != nil || ready == 0 {
		w.stalled = 0
		return ""
	}
	// The position is the size of the last read, so equal packets keep it
	// unchanged under load. It only postpones the conclusive check below.
	read := descriptorField(w.fd, "pos:")
	if read != w.read {
		w.read, w.stalled = read, 0
		return ""
	}
	if w.stalled++; w.stalled < stalledChecks {
		return ""
	}
	w.stalled = 0
	if readerRunning() {
		return ""
	}
	signals := make([]string, 0, len(w.stops))
	for _, stop := range w.stops {
		signals = append(signals, descriptorField(stop, "eventfd-count:"))
	}
	result := "ok"
	if _, err := unix.Read(w.fd, make([]byte, 65535)); err != nil {
		result = err.Error()
	}
	return fmt.Sprintf("poll=%#x read=%s last=%s stop=%s", poll[0].Revents, result, read, strings.Join(signals, ","))
}

func readerRunning() bool {
	var stacks bytes.Buffer
	if err := pprof.Lookup("goroutine").WriteTo(&stacks, 1); err != nil {
		return true
	}
	return bytes.Contains(stacks.Bytes(), []byte("fdbased.(*endpoint).dispatchLoop"))
}

func descriptorField(fd any, name string) string {
	info, err := os.ReadFile(fmt.Sprintf("/proc/self/fdinfo/%v", fd))
	if err != nil {
		return "closed"
	}
	for _, line := range strings.Split(string(info), "\n") {
		if value, found := strings.CutPrefix(line, name); found {
			return strings.TrimSpace(value)
		}
	}
	return "replaced"
}

func eventDescriptors() map[string]bool {
	found := map[string]bool{}
	entries, _ := os.ReadDir("/proc/self/fd")
	for _, entry := range entries {
		if target, _ := os.Readlink("/proc/self/fd/" + entry.Name()); target == "anon_inode:[eventfd]" {
			found[entry.Name()] = true
		}
	}
	return found
}

func watchReader(fd int, before map[string]bool) *readerWatch {
	w := &readerWatch{fd: fd}
	for name := range eventDescriptors() {
		if !before[name] {
			w.stops = append(w.stops, name)
		}
	}
	return w
}
