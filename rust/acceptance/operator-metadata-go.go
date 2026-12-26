package api

import (
	"context"
	"encoding/json"
	"os"
	"strconv"
	"testing"
)

func TestNative2450MetadataReaders(t *testing.T) {
	c, err := NewOperatorClientWithAuth(os.Getenv("FLEET_TEST_ORIGIN"), nil, os.Getenv("FLEET_TEST_ADMIN_TOKEN"), AuthModeLocalAdmin)
	if err != nil {
		t.Fatal("fixture client refused")
	}
	expected, err := strconv.Atoi(os.Getenv("METADATA_EXPECT_MCP"))
	if err != nil {
		t.Fatal("fixture count refused")
	}
	ctx := context.Background()
	counts := map[string]int{}
	all := map[string][]string{}
	for _, kind := range []string{"security", "mcp"} {
		var cursor *string
		var snapshot, revision, expiry string
		ids := map[string]bool{}
		pages := 0
		for {
			pages++
			if pages > 4 {
				t.Fatal("unbounded traversal")
			}
			var next *string
			var s, r, e string
			var truncated bool
			var rows []string
			if kind == "security" {
				p, err := c.OperatorSecurity(ctx, cursor)
				if err != nil {
					t.Fatal("unchanged Go security reader refused")
				}
				s, r, e, next, truncated = p.SnapshotID, p.SourceRevision, p.ExpiresAt, p.NextCursor, p.Truncated
				for _, row := range p.Rows {
					rows = append(rows, row.RowID)
				}
			} else {
				p, err := c.OperatorMcp(ctx, cursor)
				if err != nil {
					t.Fatal("unchanged Go MCP reader refused")
				}
				s, r, e, next, truncated = p.SnapshotID, p.SourceRevision, p.ExpiresAt, p.NextCursor, p.Truncated
				for _, row := range p.Rows {
					rows = append(rows, row.RowID)
				}
			}
			if len(rows) > 25 || truncated {
				t.Fatal("invalid bounded page")
			}
			if pages == 1 {
				snapshot, revision, expiry = s, r, e
			} else if snapshot != s || revision != r || expiry != e {
				t.Fatal("snapshot changed")
			}
			for _, id := range rows {
				if ids[id] {
					t.Fatal("duplicate row")
				}
				ids[id] = true
				all[kind] = append(all[kind], id)
			}
			cursor = next
			if cursor == nil {
				break
			}
		}
		if kind == "security" && len(ids) != 32 {
			t.Fatal("security traversal incomplete")
		}
		if kind == "mcp" && len(ids) != expected {
			t.Fatal("MCP traversal incomplete")
		}
		counts[kind] = len(ids)
	}
	raw, _ := json.Marshal(map[string]any{"unchangedGoReaders": true, "counts": counts, "rowIds": all, "projectionOnly": true, "effectsVerified": false})
	if os.WriteFile(os.Getenv("METADATA_GO_RESULT"), raw, 0600) != nil {
		t.Fatal("receipt write failed")
	}
}
