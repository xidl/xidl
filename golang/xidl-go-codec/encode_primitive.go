package json

import (
	"bytes"
	"fmt"
	"math"
	"reflect"
	"strconv"
)

func marshalPrimitive(val reflect.Value, buf *bytes.Buffer) error {
	switch val.Kind() {
	case reflect.Bool:
		if val.Bool() {
			buf.WriteString("true")
		} else {
			buf.WriteString("false")
		}
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		buf.WriteString(strconv.FormatInt(val.Int(), 10))
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		buf.WriteString(strconv.FormatUint(val.Uint(), 10))
	case reflect.Float32, reflect.Float64:
		number := val.Float()
		if math.IsNaN(number) || math.IsInf(number, 0) {
			return fmt.Errorf("json: unsupported value: %f", number)
		}
		buf.WriteString(strconv.FormatFloat(number, 'g', -1, 64))
	case reflect.String:
		writeString(val.String(), buf)
	default:
		return fmt.Errorf("json: unsupported primitive type: %s", val.Type())
	}
	return nil
}
