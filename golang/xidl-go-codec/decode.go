package json

import (
	"fmt"
	"io"
	"reflect"
)

type decoder struct {
	data []byte
	idx  int
}

func (d *decoder) skipSpace() {
	for d.idx < len(d.data) {
		c := d.data[d.idx]
		if c == ' ' || c == '\t' || c == '\r' || c == '\n' {
			d.idx++
		} else {
			break
		}
	}
}

func (d *decoder) value(v reflect.Value) error {
	d.skipSpace()
	if d.idx >= len(d.data) {
		return io.ErrUnexpectedEOF
	}

	if d.peekNull() {
		if v.Kind() == reflect.Ptr || v.Kind() == reflect.Interface {
			v.Set(reflect.Zero(v.Type()))
			d.idx += 4
			return nil
		}
		// A RawMessage or another explicit codec may own a null wire value.
		if unmarshaler, ok := indirectUnmarshaler(v); ok {
			d.idx += 4
			return unmarshaler.UnmarshalJSON([]byte("null"))
		}
		return fmt.Errorf("json: null is not a value of %s", v.Type())
	}

	if unmarshaler, ok := indirectUnmarshaler(v); ok {
		start := d.idx
		if err := d.skipValue(); err != nil {
			return err
		}
		return unmarshaler.UnmarshalJSON(d.data[start:d.idx])
	}

	if unmarshaler, ok := indirectTextUnmarshaler(v); ok {
		text, err := d.parseString()
		if err != nil {
			return err
		}
		return unmarshaler.UnmarshalText([]byte(text))
	}

	if v.Kind() == reflect.Ptr {
		if v.IsNil() {
			if !v.CanSet() {
				return fmt.Errorf("json: cannot set nil pointer")
			}
			v.Set(reflect.New(v.Type().Elem()))
		}
		return d.value(v.Elem())
	}

	switch v.Kind() {
	case reflect.Bool,
		reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64,
		reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr,
		reflect.Float32, reflect.Float64,
		reflect.String:
		return d.valuePrimitive(v)
	case reflect.Slice:
		return d.valueSlice(v)
	case reflect.Array:
		return d.valueArray(v)
	case reflect.Map:
		return d.valueMap(v)
	case reflect.Struct:
		return d.valueStruct(v)
	case reflect.Interface:
		return d.valueInterface(v)
	default:
		return fmt.Errorf("json: unsupported target type: %s", v.Type())
	}
}

func (d *decoder) peekNull() bool {
	return d.idx+4 <= len(d.data) && string(d.data[d.idx:d.idx+4]) == "null"
}

func (d *decoder) skipValue() error {
	d.skipSpace()
	if d.idx >= len(d.data) {
		return io.ErrUnexpectedEOF
	}
	c := d.data[d.idx]
	switch c {
	case '{':
		d.idx++
		for {
			d.skipSpace()
			if d.idx >= len(d.data) {
				return io.ErrUnexpectedEOF
			}
			if d.data[d.idx] == '}' {
				d.idx++
				return nil
			}
			if d.data[d.idx] != '"' {
				return fmt.Errorf("json: expected object key at offset %d", d.idx)
			}
			if err := d.skipString(); err != nil {
				return err
			}
			d.skipSpace()
			if d.idx >= len(d.data) || d.data[d.idx] != ':' {
				return fmt.Errorf("json: expected colon at offset %d", d.idx)
			}
			d.idx++
			if err := d.skipValue(); err != nil {
				return err
			}
			d.skipSpace()
			if d.idx >= len(d.data) {
				return io.ErrUnexpectedEOF
			}
			if d.data[d.idx] == ',' {
				d.idx++
				d.skipSpace()
				if d.idx >= len(d.data) {
					return io.ErrUnexpectedEOF
				}
				if d.data[d.idx] == '}' {
					return fmt.Errorf("json: trailing comma in object at offset %d", d.idx)
				}
				continue
			}
			if d.data[d.idx] == '}' {
				d.idx++
				return nil
			}
			return fmt.Errorf("json: expected comma or end of object at offset %d", d.idx)
		}
	case '[':
		d.idx++
		for {
			d.skipSpace()
			if d.idx >= len(d.data) {
				return io.ErrUnexpectedEOF
			}
			if d.data[d.idx] == ']' {
				d.idx++
				return nil
			}
			if err := d.skipValue(); err != nil {
				return err
			}
			d.skipSpace()
			if d.idx >= len(d.data) {
				return io.ErrUnexpectedEOF
			}
			if d.data[d.idx] == ',' {
				d.idx++
				d.skipSpace()
				if d.idx >= len(d.data) {
					return io.ErrUnexpectedEOF
				}
				if d.data[d.idx] == ']' {
					return fmt.Errorf("json: trailing comma in array at offset %d", d.idx)
				}
				continue
			}
			if d.data[d.idx] == ']' {
				d.idx++
				return nil
			}
			return fmt.Errorf("json: expected comma or end of array at offset %d", d.idx)
		}
	case '"':
		return d.skipString()
	case 't', 'f':
		if d.data[d.idx] == 't' {
			if d.idx+4 <= len(d.data) && string(d.data[d.idx:d.idx+4]) == "true" {
				d.idx += 4
				return nil
			}
		} else {
			if d.idx+5 <= len(d.data) && string(d.data[d.idx:d.idx+5]) == "false" {
				d.idx += 5
				return nil
			}
		}
		return fmt.Errorf("json: invalid bool at offset %d", d.idx)
	case 'n':
		if d.peekNull() {
			d.idx += 4
			return nil
		}
		return fmt.Errorf("json: invalid null at offset %d", d.idx)
	default:
		if c == '-' || (c >= '0' && c <= '9') {
			if _, err := d.parseFloat(); err != nil {
				return err
			}
			return nil
		}
		return fmt.Errorf("json: invalid character %q at offset %d", c, d.idx)
	}
}

func (d *decoder) skipString() error {
	if d.idx >= len(d.data) || d.data[d.idx] != '"' {
		return fmt.Errorf("json: expected string start at offset %d", d.idx)
	}
	d.idx++
	for d.idx < len(d.data) {
		c := d.data[d.idx]
		if c == '"' {
			d.idx++
			return nil
		}
		if c == '\\' {
			d.idx += 2
		} else {
			d.idx++
		}
	}
	return io.ErrUnexpectedEOF
}
