package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"reflect"

	xjson "github.com/xidl/xidl/golang/xidl-go-codec"
	model "xidl.test/wire/go"
	rest "xidl.test/wire/go-rest"
)

// Compare JSON values independently of object key order and without rounding uint64.
func object(data []byte) map[string]any {
	decoder := json.NewDecoder(bytes.NewReader(data))
	decoder.UseNumber()
	var fields map[string]any
	if err := decoder.Decode(&fields); err != nil {
		panic(err)
	}
	return fields
}

func accepts[T any](path string, input []byte) bool {
	var value T
	if err := xjson.Unmarshal(input, &value); err != nil {
		return false
	}
	wire, err := xjson.Marshal(value)
	if err != nil {
		panic(err)
	}
	original := object(input)
	for key, field := range object(wire) {
		if expected, ok := original[key]; !ok || !reflect.DeepEqual(field, expected) {
			panic(fmt.Sprintf("%s: changed %q", path, key))
		}
	}
	var decoded T
	if err := xjson.Unmarshal(wire, &decoded); err != nil || !reflect.DeepEqual(value, decoded) {
		panic(fmt.Sprintf("%s: round trip failed for %T: %s", path, value, wire))
	}
	return true
}

func main() {
	reserved := model.NewProbeCountRule(model.Count{Extras: map[string]int32{"kind": 1}})
	if _, err := xjson.Marshal(reserved); err == nil {
		panic("a flattened map replaced the discriminator")
	}
	for _, path := range os.Args[1:] {
		input, err := os.ReadFile(path)
		if err != nil {
			panic(err)
		}
		ok := accepts[model.Probe](path, input)
		if ok != accepts[rest.Probe](path, input) {
			panic(fmt.Sprintf("%s: Go and Go REST disagree", path))
		}
		if ok {
			fmt.Println("accept", path)
		} else {
			fmt.Println("reject", path)
		}
	}
}
