package json

import (
	"fmt"
	"io"
	"reflect"
	"strconv"
)

func (d *decoder) valueSlice(v reflect.Value) error {
	if d.data[d.idx] != '[' {
		return fmt.Errorf("json: expected array for slice at offset %d", d.idx)
	}
	d.idx++

	v.Set(reflect.MakeSlice(v.Type(), 0, 0))
	for {
		d.skipSpace()
		if d.idx >= len(d.data) {
			return io.ErrUnexpectedEOF
		}
		if d.data[d.idx] == ']' {
			d.idx++
			return nil
		}

		element := reflect.New(v.Type().Elem()).Elem()
		if err := d.value(element); err != nil {
			return err
		}
		v.Set(reflect.Append(v, element))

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
}

func (d *decoder) valueArray(v reflect.Value) error {
	if d.data[d.idx] != '[' {
		return fmt.Errorf("json: expected array at offset %d", d.idx)
	}
	d.idx++

	index := 0
	length := v.Len()
	for {
		d.skipSpace()
		if d.idx >= len(d.data) {
			return io.ErrUnexpectedEOF
		}
		if d.data[d.idx] == ']' {
			d.idx++
			if index != length {
				return fmt.Errorf("json: fixed array requires %d elements, got %d", length, index)
			}
			return nil
		}

		if index < length {
			if err := d.value(v.Index(index)); err != nil {
				return err
			}
			index++
		} else {
			return fmt.Errorf("json: fixed array requires %d elements, got more", length)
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
			if index != length {
				return fmt.Errorf("json: fixed array requires %d elements, got %d", length, index)
			}
			return nil
		}
		return fmt.Errorf("json: expected comma or end of array at offset %d", d.idx)
	}
}

func (d *decoder) valueMap(v reflect.Value) error {
	if d.data[d.idx] != '{' {
		return fmt.Errorf("json: expected object for map at offset %d", d.idx)
	}
	d.idx++

	if v.IsNil() {
		v.Set(reflect.MakeMap(v.Type()))
	}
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
		keyText, err := d.parseString()
		if err != nil {
			return err
		}
		mapKey, err := mapKeyValue(v.Type().Key(), keyText)
		if err != nil {
			return err
		}

		d.skipSpace()
		if d.idx >= len(d.data) || d.data[d.idx] != ':' {
			return fmt.Errorf("json: expected colon at offset %d", d.idx)
		}
		d.idx++

		mapValue := reflect.New(v.Type().Elem()).Elem()
		if err := d.value(mapValue); err != nil {
			return err
		}
		v.SetMapIndex(mapKey, mapValue)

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
}

func mapKeyValue(keyType reflect.Type, text string) (reflect.Value, error) {
	mapKey := reflect.New(keyType).Elem()
	if unmarshaler, ok := indirectTextUnmarshaler(mapKey); ok {
		if err := unmarshaler.UnmarshalText([]byte(text)); err != nil {
			return reflect.Value{}, err
		}
		return mapKey, nil
	}
	switch keyType.Kind() {
	case reflect.String:
		mapKey.SetString(text)
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		value, err := strconv.ParseInt(text, 10, keyType.Bits())
		if err != nil {
			return reflect.Value{}, err
		}
		mapKey.SetInt(value)
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		value, err := strconv.ParseUint(text, 10, keyType.Bits())
		if err != nil {
			return reflect.Value{}, err
		}
		mapKey.SetUint(value)
	default:
		return reflect.Value{}, fmt.Errorf("json: unsupported map key type: %s", keyType)
	}
	return mapKey, nil
}
