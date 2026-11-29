package json

import (
	"fmt"
	"reflect"
)

func (d *decoder) valuePrimitive(v reflect.Value) error {
	switch v.Kind() {
	case reflect.Bool:
		value, err := d.parseBool()
		if err != nil {
			return err
		}
		v.SetBool(value)
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		value, err := d.parseInt()
		if err != nil {
			return err
		}
		if v.OverflowInt(value) {
			return fmt.Errorf("json: integer %d overflows %s", value, v.Type())
		}
		v.SetInt(value)
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		value, err := d.parseUint()
		if err != nil {
			return err
		}
		if v.OverflowUint(value) {
			return fmt.Errorf("json: integer %d overflows %s", value, v.Type())
		}
		v.SetUint(value)
	case reflect.Float32, reflect.Float64:
		value, err := d.parseFloat()
		if err != nil {
			return err
		}
		v.SetFloat(value)
	case reflect.String:
		value, err := d.parseString()
		if err != nil {
			return err
		}
		v.SetString(value)
	default:
		return fmt.Errorf("json: unsupported primitive type: %s", v.Type())
	}
	return nil
}
