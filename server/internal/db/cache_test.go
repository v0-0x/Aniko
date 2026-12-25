package db

import (
	"path/filepath"
	"testing"
	"time"
)

// What expired a while ago is kept for when the network is gone; what
// expired long ago goes.
func TestPruneCache(t *testing.T) {
	d, err := Open(filepath.Join(t.TempDir(), "a.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer d.Close()
	d.SetCache("fresh", 1, time.Hour)
	d.SetCache("forever", 1, 0)
	for key, ago := range map[string]time.Duration{"stale": 24 * time.Hour, "old": 100 * 24 * time.Hour} {
		d.SetCache(key, 1, time.Hour)
		if _, err := d.Write(`UPDATE cache SET expires_at = ? WHERE key = ?`, time.Now().Add(-ago).Unix(), key); err != nil {
			t.Fatal(err)
		}
	}
	d.PruneCache(60 * 24 * time.Hour)
	var n int
	for key, want := range map[string]bool{"fresh": true, "forever": true, "stale": true, "old": false} {
		if got := d.GetStaleCache(key, &n); got != want {
			t.Errorf("%s kept: %v, want %v", key, got, want)
		}
	}
}
