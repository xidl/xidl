package json

import (
	"fmt"
	"io"
	"reflect"
	"strings"
)

func (d *decoder) valueStruct(v reflect.Value) error {
	if d.data[d.idx] != '{' {
		return fmt.Errorf("json: expected object for struct at offset %d", d.idx)
	}
	d.idx++

	fields := getFields(v.Type())
	if fields.catchAllErr != nil {
		return fields.catchAllErr
	}

	fieldsByName := make(map[string]field)
	for _, item := range fields.list {
		fieldsByName[item.name] = item
	}

	seen := make(map[string]bool)
	var catchAllMap reflect.Value

	for {
		d.skipSpace()
		if d.idx >= len(d.data) {
			return io.ErrUnexpectedEOF
		}
		if d.data[d.idx] == '}' {
			d.idx++
			return fields.validatePresence(v, seen)
		}

		if d.data[d.idx] != '"' {
			return fmt.Errorf("json: expected object key at offset %d", d.idx)
		}
		key, err := d.parseString()
		if err != nil {
			return err
		}

		d.skipSpace()
		if d.idx >= len(d.data) || d.data[d.idx] != ':' {
			return fmt.Errorf("json: expected colon at offset %d", d.idx)
		}
		d.idx++

		item, ok := fieldsByName[key]
		if !ok && fields.closed {
			return fmt.Errorf("json: unknown field %q in %s", key, v.Type())
		}
		if !ok {
			lowerKey := strings.ToLower(key)
			for _, candidate := range fields.list {
				if !candidate.required && strings.ToLower(candidate.name) == lowerKey {
					item = candidate
					ok = true
					break
				}
			}
		}

		if ok {
			seen[item.name] = true
			fieldValue, err := mutableFieldValue(v, item.index)
			if err != nil {
				return err
			}
			d.skipSpace()
			if item.asString && !d.peekNull() {
				text, err := d.parseString()
				if err != nil {
					return err
				}
				subDecoder := &decoder{data: []byte(text)}
				if err := subDecoder.value(fieldValue); err != nil {
					return err
				}
			} else if err := d.value(fieldValue); err != nil {
				return err
			}
		} else if fields.catchAll != nil {
			if !catchAllMap.IsValid() {
				catchAllMap, err = d.catchAllMap(v, fields.catchAll.index)
				if err != nil {
					return err
				}
			}
			mapValue := reflect.New(catchAllMap.Type().Elem()).Elem()
			if err := d.value(mapValue); err != nil {
				return err
			}
			mapKey := reflect.ValueOf(key)
			if mapKey.Type() != catchAllMap.Type().Key() {
				mapKey = mapKey.Convert(catchAllMap.Type().Key())
			}
			catchAllMap.SetMapIndex(mapKey, mapValue)
		} else if err := d.skipValue(); err != nil {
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
			return fields.validatePresence(v, seen)
		}
		return fmt.Errorf("json: expected comma or end of object at offset %d", d.idx)
	}
}

func mutableFieldValue(value reflect.Value, index []int) (reflect.Value, error) {
	for _, fieldIndex := range index {
		if value.Kind() == reflect.Ptr {
			if value.IsNil() {
				if !value.CanSet() {
					return reflect.Value{}, fmt.Errorf("json: cannot set embedded pointer field")
				}
				value.Set(reflect.New(value.Type().Elem()))
			}
			value = value.Elem()
		}
		value = value.Field(fieldIndex)
	}
	return value, nil
}

func (d *decoder) catchAllMap(value reflect.Value, index []int) (reflect.Value, error) {
	catchAllValue, err := mutableFieldValue(value, index)
	if err != nil {
		return reflect.Value{}, err
	}
	for catchAllValue.Kind() == reflect.Ptr {
		if catchAllValue.IsNil() {
			catchAllValue.Set(reflect.New(catchAllValue.Type().Elem()))
		}
		catchAllValue = catchAllValue.Elem()
	}

	switch catchAllValue.Kind() {
	case reflect.Map:
		if catchAllValue.IsNil() {
			catchAllValue.Set(reflect.MakeMap(catchAllValue.Type()))
		}
		return catchAllValue, nil
	case reflect.Interface:
		if catchAllValue.IsNil() || catchAllValue.Elem().Kind() != reflect.Map {
			catchAllValue.Set(reflect.ValueOf(make(map[string]any)))
		}
		return catchAllValue.Elem(), nil
	default:
		return reflect.Value{}, fmt.Errorf("json: unsupported catch-all type: %s", catchAllValue.Type())
	}
}
