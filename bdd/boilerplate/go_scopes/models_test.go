package api

import (
	"reflect"
	"sources"
	"testing"

	json "github.com/xidl/xidl/golang/xidl-go-codec"
)

func entry() LedgerEntry {
	detail := LedgerDetail{Message: "first entry"}
	return LedgerEntry{
		LedgerBase: LedgerBase{Id: "entry-1"},
		Detail:     detail,
		Trail:      []LedgerDetail{detail},
		Labels:     map[string]LedgerDetail{"primary": detail},
		Pair:       LedgerDetails{detail, {Message: "second entry"}},
		State:      LedgerInitial,
		Root:       Detail{Code: 41},
		Origin:     sources.HttpApiDetail{Source: "imported"},
	}
}

func TestDeclaredScopesSurviveRoundTrips(t *testing.T) {
	value := LedgerHttpApiReceipt{
		Attempt: 3,
		Detail:  LedgerDetail{Message: "parent module"},
		Root:    Detail{Code: 42},
		Entry:   entry(),
	}
	wire, err := json.Marshal(value)
	if err != nil {
		t.Fatal(err)
	}
	var decoded LedgerHttpApiReceipt
	if err := json.Unmarshal(wire, &decoded); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(value, decoded) {
		t.Fatalf("scope or wire shape changed: %s", wire)
	}
	if len(decoded.Entry.Pair) != int(LedgerWidth) {
		t.Fatal("array bound lost its declaring scope")
	}
	if InitialState != sources.HTTPStateReady {
		t.Fatal("imported enum constant lost its declaring name")
	}
	view := LedgerEntriesView{Message: "interface alias"}
	envelope := LedgerEntriesEnvelope{Entry: decoded.Entry, Detail: view}
	if envelope.Detail.Message != view.Message {
		t.Fatal("interface export lost its declaring scope")
	}
}

func TestUnionPayloadUsesTheDeclaredType(t *testing.T) {
	value := NewLedgerChangeDetail(LedgerDetail{Message: "changed"})
	wire, err := json.Marshal(value)
	if err != nil {
		t.Fatal(err)
	}
	var decoded LedgerChange
	if err := json.Unmarshal(wire, &decoded); err != nil {
		t.Fatal(err)
	}
	detail, ok := decoded.AsDetail()
	if !ok || detail.Message != "changed" || decoded.Tag() != "open" {
		t.Fatalf("wrong discriminator or scoped payload: %s", wire)
	}
	for _, wire := range []string{
		`{"tag":"open","data":{"message":7}}`,
		`{"tag":"missing","data":{"message":"changed"}}`,
	} {
		if err := json.Unmarshal([]byte(wire), &decoded); err == nil {
			t.Fatalf("accepted invalid scoped union: %s", wire)
		}
	}
}

func TestScopedEnumAndArrayRejectOtherWireShapes(t *testing.T) {
	var state LedgerState
	if err := json.Unmarshal([]byte(`"missing"`), &state); err == nil {
		t.Fatal("accepted undeclared enum member")
	}
	var pair LedgerDetails
	if err := json.Unmarshal([]byte(`[{"message":"one"}]`), &pair); err == nil {
		t.Fatal("accepted an array shorter than the scoped bound")
	}
}

func TestImportedConstructedDeclarationsRemainUsable(t *testing.T) {
	value := ImportedExports{
		Detail:  sources.SourceDetail{Message: "declared"},
		Alias:   sources.SourceAlias{Message: "aliased"},
		Payload: sources.SourceEventPayload{Message: "nested"},
	}
	wire, err := json.Marshal(value)
	if err != nil {
		t.Fatal(err)
	}
	var decoded ImportedExports
	if err := json.Unmarshal(wire, &decoded); err != nil {
		t.Fatal(err)
	}
	if decoded != value {
		t.Fatalf("imported declaration identity changed: %+v", decoded)
	}
}

func TestScopedFlattenedMembers(t *testing.T) {
	for _, sample := range []struct {
		wire   string
		detail *LedgerDetail
	}{
		{`{"message":"ready","color":"red"}`, &LedgerDetail{Message: "ready"}},
		{`{"color":"red"}`, nil},
	} {
		var decoded LedgerMetadata
		if err := json.Unmarshal([]byte(sample.wire), &decoded); err != nil {
			t.Fatal(err)
		}
		want := LedgerMetadata{Detail: sample.detail, Labels: map[string]string{"color": "red"}}
		if !reflect.DeepEqual(decoded, want) {
			t.Fatalf("wrong promoted fields for %s: %+v", sample.wire, decoded)
		}
		decoded.Hidden = &LedgerDetail{Message: "internal"}
		wire, err := json.Marshal(decoded)
		if err != nil {
			t.Fatal(err)
		}
		var got, expected map[string]string
		if err := json.Unmarshal(wire, &got); err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal([]byte(sample.wire), &expected); err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, expected) {
			t.Fatalf("expected %s, got %s", sample.wire, wire)
		}
	}
}
