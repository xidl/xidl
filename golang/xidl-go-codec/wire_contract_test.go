package json

import "testing"

func TestFixedArraysRejectLostOrInventedCells(t *testing.T) {
	for _, wire := range []string{`[]`, `[[1,2,3]]`, `[[1,2],[3,4,5]]`, `[[1,2,3],[4,5,6],[7,8,9]]`, `[[1,2,3,4],[5,6,7]]`, `[[1,null,3],[4,5,6]]`, `null`} {
		var grid [2][3]int32
		if err := Unmarshal([]byte(wire), &grid); err == nil {
			t.Fatalf("accepted malformed grid: %s", wire)
		}
	}
	var grid [2][3]int32
	if err := Unmarshal([]byte(`[[0,1,2],[3,4,5]]`), &grid); err != nil {
		t.Fatal(err)
	}
	if grid != [2][3]int32{{0, 1, 2}, {3, 4, 5}} {
		t.Fatal(grid)
	}
}

func TestIDLRequiredPresenceAndNull(t *testing.T) {
	type Input struct {
		Count int32   `xjson:"count"`
		Note  *string `xjson:"note,omitempty"`
	}
	for _, wire := range []string{`null`, `{}`, `{"Count":1}`, `{"count":null}`, `{"count":1.5}`, `{"count":1e0}`, `{"count":2147483648}`} {
		var input Input
		if err := Unmarshal([]byte(wire), &input); err == nil {
			t.Fatalf("accepted %s", wire)
		}
	}
	var input Input
	if err := Unmarshal([]byte(`{"count":0,"note":null}`), &input); err != nil {
		t.Fatal(err)
	}
	if input.Count != 0 || input.Note != nil {
		t.Fatal(input)
	}
}

func TestOctetsUseNumericArrays(t *testing.T) {
	for _, input := range [][]byte{nil, {}, {0, 127, 255}} {
		wire, err := Marshal(input)
		if err != nil {
			t.Fatal(err)
		}
		if len(wire) == 0 || wire[0] != '[' {
			t.Fatalf("octet wire: %s", wire)
		}
		var output []byte
		if err := Unmarshal(wire, &output); err != nil {
			t.Fatal(err)
		}
		if len(output) != len(input) {
			t.Fatalf("octet count changed: %s", wire)
		}
	}
	for _, wire := range []string{`"AH//"`, `[256]`, `[-1]`, `[null]`, `null`} {
		var output []byte
		if err := Unmarshal([]byte(wire), &output); err == nil {
			t.Fatalf("accepted %s", wire)
		}
	}
}

func TestClosedObjectChecksOnlyTheDeclaringOwner(t *testing.T) {
	type Base struct {
		_      ClosedObject
		Note   *string `xjson:"wireNote,omitempty"`
		Hidden string  `xjson:"-"`
	}
	type Open struct {
		Base
		Child Base `xjson:"child"`
	}
	type Closed struct {
		_ ClosedObject
		Base
		Count int `xjson:"count"`
	}
	var open Open
	if err := Unmarshal([]byte(`{"WIRENOTE":"open","extra":1,"child":{"wireNote":"nested"}}`), &open); err != nil {
		t.Fatal(err)
	}
	if open.Note == nil || *open.Note != "open" || open.Child.Note == nil || *open.Child.Note != "nested" {
		t.Fatalf("wrong inherited or nested fields: %+v", open)
	}
	if err := Unmarshal([]byte(`{"child":{"WIRENOTE":"typo"}}`), &open); err == nil {
		t.Fatal("nested closed object accepted a misspelling")
	}
	var closed Closed
	if err := Unmarshal([]byte(`{"wireNote":"ok","count":2}`), &closed); err != nil {
		t.Fatal(err)
	}
	for _, key := range []string{"extra", "WIRENOTE", "Note", "Hidden"} {
		if err := Unmarshal([]byte(`{"count":2,"`+key+`":"typo"}`), &closed); err == nil {
			t.Errorf("accepted undeclared key %q", key)
		}
	}
}

func TestClosedObjectRejectsACatchAll(t *testing.T) {
	var invalid struct {
		_     ClosedObject
		Extra map[string]string `xjson:",flatten"`
	}
	if _, err := Marshal(invalid); err == nil {
		t.Error("encoded a closed object with a catch-all")
	}
	if err := Unmarshal([]byte(`{}`), &invalid); err == nil {
		t.Error("decoded a closed object with a catch-all")
	}
}
