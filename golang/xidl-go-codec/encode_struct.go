package json

import (
	"bytes"
	"fmt"
	"reflect"
	"sort"
)

func marshalStruct(val reflect.Value, buf *bytes.Buffer) error {
	fields := getFields(val.Type())
	if fields.catchAllErr != nil {
		return fields.catchAllErr
	}

	buf.WriteByte('{')
	first := true
	namedKeys := make(map[string]bool)
	for _, item := range fields.list {
		namedKeys[item.name] = true
	}

	for _, item := range fields.list {
		fieldValue := fieldByIndex(val, item.index)
		if !fieldValue.IsValid() {
			continue
		}
		if item.omitempty && isEmptyValue(fieldValue) {
			continue
		}
		if err := marshalJSONField(item.name, fieldValue, item.asString, &first, buf); err != nil {
			return err
		}
	}

	if fields.catchAll != nil {
		fieldValue := fieldByIndex(val, fields.catchAll.index)
		if fieldValue.IsValid() {
			if err := marshalCatchAll(fieldValue, namedKeys, &first, buf); err != nil {
				return err
			}
		}
	}

	buf.WriteByte('}')
	return nil
}

func marshalCatchAll(
	val reflect.Value,
	namedKeys map[string]bool,
	first *bool,
	buf *bytes.Buffer,
) error {
	for val.Kind() == reflect.Interface || val.Kind() == reflect.Ptr {
		if val.IsNil() {
			return nil
		}
		val = val.Elem()
	}
	if !val.IsValid() {
		return nil
	}

	switch val.Kind() {
	case reflect.Map:
		if val.IsNil() {
			return nil
		}
		if val.Type().Key().Kind() != reflect.String {
			return fmt.Errorf(
				"json: catch-all flatten map key type must be string, got %s",
				val.Type().Key(),
			)
		}
		type keyString struct {
			key   reflect.Value
			value string
		}
		keys := make([]keyString, 0, val.Len())
		for _, key := range val.MapKeys() {
			text := key.String()
			if !namedKeys[text] {
				keys = append(keys, keyString{key: key, value: text})
			}
		}
		sort.Slice(keys, func(left, right int) bool {
			return keys[left].value < keys[right].value
		})
		for _, key := range keys {
			if err := marshalJSONField(key.value, val.MapIndex(key.key), false, first, buf); err != nil {
				return err
			}
		}
		return nil
	case reflect.Struct:
		fields := getFields(val.Type())
		if fields.catchAllErr != nil {
			return fields.catchAllErr
		}
		for _, item := range fields.list {
			if namedKeys[item.name] {
				continue
			}
			fieldValue := fieldByIndex(val, item.index)
			if !fieldValue.IsValid() {
				continue
			}
			if item.omitempty && isEmptyValue(fieldValue) {
				continue
			}
			if err := marshalJSONField(item.name, fieldValue, item.asString, first, buf); err != nil {
				return err
			}
		}
		if fields.catchAll != nil {
			fieldValue := fieldByIndex(val, fields.catchAll.index)
			if fieldValue.IsValid() {
				if err := marshalCatchAll(fieldValue, namedKeys, first, buf); err != nil {
					return err
				}
			}
		}
		return nil
	default:
		return fmt.Errorf("json: unsupported catch-all flatten type: %s", val.Type())
	}
}

func marshalJSONField(
	name string,
	val reflect.Value,
	asString bool,
	first *bool,
	buf *bytes.Buffer,
) error {
	if !*first {
		buf.WriteByte(',')
	}
	*first = false
	writeString(name, buf)
	buf.WriteByte(':')
	if asString {
		var encoded bytes.Buffer
		if err := marshalValue(val, &encoded); err != nil {
			return err
		}
		writeString(encoded.String(), buf)
		return nil
	}
	return marshalValue(val, buf)
}

func fieldByIndex(value reflect.Value, index []int) reflect.Value {
	for _, fieldIndex := range index {
		if value.Kind() == reflect.Ptr {
			if value.IsNil() {
				return reflect.Value{}
			}
			value = value.Elem()
		}
		value = value.Field(fieldIndex)
	}
	return value
}

func isEmptyValue(value reflect.Value) bool {
	if !value.IsValid() {
		return true
	}
	switch value.Kind() {
	case reflect.Array, reflect.Map, reflect.Slice, reflect.String:
		return value.Len() == 0
	case reflect.Bool:
		return !value.Bool()
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		return value.Int() == 0
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		return value.Uint() == 0
	case reflect.Float32, reflect.Float64:
		return value.Float() == 0
	case reflect.Interface, reflect.Ptr:
		return value.IsNil()
	}
	return false
}
