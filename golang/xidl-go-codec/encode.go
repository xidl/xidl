package json

import (
	"bytes"
	"encoding"
	"fmt"
	"reflect"
)

func marshalValue(val reflect.Value, buf *bytes.Buffer) error {
	if !val.IsValid() {
		buf.WriteString("null")
		return nil
	}

	if val.CanInterface() {
		if marshaler, ok := val.Interface().(Marshaler); ok {
			if val.Kind() == reflect.Ptr && val.IsNil() {
				buf.WriteString("null")
				return nil
			}
			data, err := marshaler.MarshalJSON()
			if err != nil {
				return err
			}
			buf.Write(data)
			return nil
		}
	}

	if val.CanAddr() {
		pointer := val.Addr()
		if pointer.CanInterface() {
			if marshaler, ok := pointer.Interface().(Marshaler); ok {
				data, err := marshaler.MarshalJSON()
				if err != nil {
					return err
				}
				buf.Write(data)
				return nil
			}
		}
	}

	if val.CanInterface() {
		if marshaler, ok := val.Interface().(encoding.TextMarshaler); ok {
			if val.Kind() == reflect.Ptr && val.IsNil() {
				buf.WriteString("null")
				return nil
			}
			data, err := marshaler.MarshalText()
			if err != nil {
				return err
			}
			writeString(string(data), buf)
			return nil
		}
	}
	if val.CanAddr() {
		pointer := val.Addr()
		if pointer.CanInterface() {
			if marshaler, ok := pointer.Interface().(encoding.TextMarshaler); ok {
				data, err := marshaler.MarshalText()
				if err != nil {
					return err
				}
				writeString(string(data), buf)
				return nil
			}
		}
	}

	switch val.Kind() {
	case reflect.Interface, reflect.Ptr:
		if val.IsNil() {
			buf.WriteString("null")
			return nil
		}
		return marshalValue(val.Elem(), buf)
	case reflect.Bool,
		reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64,
		reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr,
		reflect.Float32, reflect.Float64,
		reflect.String:
		return marshalPrimitive(val, buf)
	case reflect.Slice, reflect.Array:
		return marshalSequence(val, buf)
	case reflect.Map:
		return marshalMap(val, buf)
	case reflect.Struct:
		return marshalStruct(val, buf)
	default:
		return fmt.Errorf("json: unsupported type: %s", val.Type())
	}
}
