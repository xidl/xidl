package xidlgo

import (
	"errors"
	json "github.com/xidl/xidl/golang/xidl-go-codec"
	"strings"
	"testing"
)

type bound64 = N[D6, D4]

func TestBoundedStringCountsUnicodeScalars(t *testing.T) {
	value, err := NewBoundedString[D3]("a🚀b")
	if err != nil {
		t.Fatalf("expected valid 3-scalar string, got %v", err)
	}
	if value.String() != "a🚀b" {
		t.Fatalf("unexpected value: %q", value.String())
	}
	if value.Max() != 3 {
		t.Fatalf("unexpected max: %d", value.Max())
	}
	if (BoundedString[bound64]("")).Max() != 64 {
		t.Fatalf("expected composed bound 64")
	}

	_, err = NewBoundedString[D3]("a🚀bc")
	var exceeded BoundExceeded
	if !errors.As(err, &exceeded) || exceeded.Collection != "string" || exceeded.Actual != 4 || exceeded.Maximum != 3 {
		t.Fatalf("expected BoundExceeded(string, 4, 3), got %v", err)
	}
}

func TestBoundedStringWireRoundTripAndMapKeys(t *testing.T) {
	type payload struct {
		Name BoundedString[D3]                       `xjson:"name"`
		Tags map[BoundedString[D2]]BoundedString[D2] `xjson:"tags"`
	}
	input := `{"name":"a\ud83d\ude80b","tags":{"🚀":"😀😁"}}`
	var decoded payload
	if err := json.Unmarshal([]byte(input), &decoded); err != nil {
		t.Fatalf("expected valid bounded string payload, got %v", err)
	}
	if decoded.Name != "a🚀b" {
		t.Fatalf("unexpected decoded name: %q", decoded.Name)
	}
	if decoded.Tags["🚀"] != "😀😁" {
		t.Fatalf("unexpected decoded map entry: %q", decoded.Tags["🚀"])
	}
	encoded, err := json.Marshal(decoded)
	if err != nil {
		t.Fatalf("expected valid marshal, got %v", err)
	}
	var roundTrip payload
	if err := json.Unmarshal(encoded, &roundTrip); err != nil {
		t.Fatalf("expected valid round trip, got %v", err)
	}
	if roundTrip.Name != decoded.Name || roundTrip.Tags["🚀"] != "😀😁" {
		t.Fatalf("round trip mismatch: %+v", roundTrip)
	}
}

func TestBoundedStringRejectsOverflowAndInvalidWireValues(t *testing.T) {
	for _, wire := range []string{`"a🚀bc"`, `"\ud83d\ude80\ud83d\ude80\ud83d\ude80\ud83d\ude80"`} {
		value := BoundedString[D3]("ok")
		err := json.Unmarshal([]byte(wire), &value)
		var exceeded BoundExceeded
		if !errors.As(err, &exceeded) || exceeded.Collection != "string" || exceeded.Actual != 4 || exceeded.Maximum != 3 {
			t.Fatalf("wire %s: expected BoundExceeded(string, 4, 3), got %v", wire, err)
		}
		if value != "ok" {
			t.Fatalf("wire %s mutated receiver on error: %q", wire, value)
		}
	}
	for _, wire := range []string{`123`, `null`} {
		value := BoundedString[D3]("ok")
		err := json.Unmarshal([]byte(wire), &value)
		var exceeded BoundExceeded
		if err == nil || errors.As(err, &exceeded) || !strings.Contains(err.Error(), "xidl string:") {
			t.Fatalf("wire %s: expected non-string xidl error, got %v", wire, err)
		}
		if value != "ok" {
			t.Fatalf("wire %s mutated receiver on error: %q", wire, value)
		}
	}

	textVal := BoundedString[D3]("ok")
	var exceeded BoundExceeded
	if err := textVal.UnmarshalText([]byte("a🚀bc")); !errors.As(err, &exceeded) || exceeded.Actual != 4 || exceeded.Maximum != 3 {
		t.Fatalf("expected BoundExceeded from UnmarshalText, got %v", err)
	}
	if err := textVal.UnmarshalText([]byte{0xff}); err == nil || !strings.Contains(err.Error(), "invalid UTF-8") {
		t.Fatalf("expected invalid UTF-8 error, got %v", err)
	}
	if textVal != "ok" {
		t.Fatalf("UnmarshalText mutated receiver on error: %q", textVal)
	}
	var badMap map[BoundedString[D2]]BoundedString[D2]
	if err := json.Unmarshal([]byte(`{"🚀ab":"ok"}`), &badMap); !errors.As(err, &exceeded) || exceeded.Actual != 3 || exceeded.Maximum != 2 {
		t.Fatalf("expected BoundExceeded for map key overflow, got %v", err)
	}
	if err := json.Unmarshal([]byte(`{"🚀":"😀😁!"}`), &badMap); !errors.As(err, &exceeded) || exceeded.Actual != 3 || exceeded.Maximum != 2 {
		t.Fatalf("expected BoundExceeded for map value overflow, got %v", err)
	}

	oversized := BoundedString[D2]("abc")
	if _, err := json.Marshal(oversized); !errors.As(err, &exceeded) || exceeded.Actual != 3 || exceeded.Maximum != 2 {
		t.Fatalf("expected BoundExceeded from MarshalJSON, got %v", err)
	}
	if _, err := oversized.MarshalText(); !errors.As(err, &exceeded) || exceeded.Actual != 3 || exceeded.Maximum != 2 {
		t.Fatalf("expected BoundExceeded from MarshalText, got %v", err)
	}
	if _, err := NewBoundedString[D3](string([]byte{0xff})); err == nil || !strings.Contains(err.Error(), "invalid UTF-8") {
		t.Fatalf("expected invalid UTF-8 from NewBoundedString, got %v", err)
	}

	if v, err := NewBoundedString[D0](""); err != nil || v != "" {
		t.Fatalf("expected empty D0 string to succeed, got (%q, %v)", v, err)
	}
	if _, err := NewBoundedString[D0]("a"); !errors.As(err, &exceeded) || exceeded.Actual != 1 || exceeded.Maximum != 0 {
		t.Fatalf("expected BoundExceeded(string, 1, 0), got %v", err)
	}
}

func TestOptionalBoundedStringNullRemainsAbsent(t *testing.T) {
	initial := BoundedString[D4]("ok")
	target := struct {
		Note *BoundedString[D4] `xjson:"note,omitempty"`
	}{Note: &initial}
	if err := json.Unmarshal([]byte(`{"note":null}`), &target); err != nil {
		t.Fatal(err)
	}
	if target.Note != nil {
		t.Fatal("null must clear optional bounded string pointer")
	}
}
