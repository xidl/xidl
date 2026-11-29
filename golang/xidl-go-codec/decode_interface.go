package json

import (
	"fmt"
	"io"
	"reflect"
)

func (d *decoder) valueInterface(v reflect.Value) error {
	if v.NumMethod() != 0 {
		return fmt.Errorf("json: cannot unmarshal into interface with methods: %s", v.Type())
	}
	if !v.IsNil() {
		element := v.Elem()
		if element.Kind() == reflect.Ptr || element.Kind() == reflect.Map {
			return d.value(element)
		}
	}
	var value any
	if err := d.any(&value); err != nil {
		return err
	}
	v.Set(reflect.ValueOf(value))
	return nil
}

func (d *decoder) any(value *any) error {
	d.skipSpace()
	if d.idx >= len(d.data) {
		return io.ErrUnexpectedEOF
	}
	switch d.data[d.idx] {
	case '{':
		object := make(map[string]any)
		if err := d.value(reflect.ValueOf(&object).Elem()); err != nil {
			return err
		}
		*value = object
	case '[':
		var array []any
		if err := d.value(reflect.ValueOf(&array).Elem()); err != nil {
			return err
		}
		*value = array
	case '"':
		text, err := d.parseString()
		if err != nil {
			return err
		}
		*value = text
	case 't', 'f':
		boolean, err := d.parseBool()
		if err != nil {
			return err
		}
		*value = boolean
	case 'n':
		if d.peekNull() {
			d.idx += 4
			*value = nil
			return nil
		}
		return fmt.Errorf("json: invalid null value")
	default:
		c := d.data[d.idx]
		if c == '-' || (c >= '0' && c <= '9') {
			number, err := d.parseFloat()
			if err != nil {
				return err
			}
			*value = number
			return nil
		}
		return fmt.Errorf("json: invalid character %q at offset %d", c, d.idx)
	}
	return nil
}
