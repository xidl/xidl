package json

import (
	"bytes"
	"encoding"
	"fmt"
	"reflect"
	"sort"
	"strconv"
)

func marshalSequence(val reflect.Value, buf *bytes.Buffer) error {
	buf.WriteByte('[')
	for index := 0; index < val.Len(); index++ {
		if index > 0 {
			buf.WriteByte(',')
		}
		if err := marshalValue(val.Index(index), buf); err != nil {
			return err
		}
	}
	buf.WriteByte(']')
	return nil
}

func marshalMap(val reflect.Value, buf *bytes.Buffer) error {
	type keyString struct {
		key   reflect.Value
		value string
	}

	keys := make([]keyString, 0, val.Len())
	for _, key := range val.MapKeys() {
		text, err := mapKeyText(key)
		if err != nil {
			return err
		}
		keys = append(keys, keyString{key: key, value: text})
	}
	sort.Slice(keys, func(left, right int) bool {
		return keys[left].value < keys[right].value
	})

	buf.WriteByte('{')
	for index, key := range keys {
		if index > 0 {
			buf.WriteByte(',')
		}
		writeString(key.value, buf)
		buf.WriteByte(':')
		if err := marshalValue(val.MapIndex(key.key), buf); err != nil {
			return err
		}
	}
	buf.WriteByte('}')
	return nil
}

func mapKeyText(key reflect.Value) (string, error) {
	if key.CanInterface() {
		if marshaler, ok := key.Interface().(encoding.TextMarshaler); ok {
			data, err := marshaler.MarshalText()
			if err != nil {
				return "", err
			}
			return string(data), nil
		}
	}
	switch key.Kind() {
	case reflect.String:
		return key.String(), nil
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		return strconv.FormatInt(key.Int(), 10), nil
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		return strconv.FormatUint(key.Uint(), 10), nil
	}
	if key.CanInterface() {
		if marshaler, ok := key.Interface().(encoding.TextMarshaler); ok {
			data, err := marshaler.MarshalText()
			if err != nil {
				return "", err
			}
			return string(data), nil
		}
		if key.CanAddr() {
			if marshaler, ok := key.Addr().Interface().(encoding.TextMarshaler); ok {
				data, err := marshaler.MarshalText()
				if err != nil {
					return "", err
				}
				return string(data), nil
			}
		}
	}
	return "", fmt.Errorf("json: unsupported map key type: %s", key.Type())
}
