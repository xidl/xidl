package xidlgorest

import (
	"errors"
	"fmt"
	"io"
	"math"
	"net/http"
	"reflect"
	"unicode/utf8"

	"github.com/gin-gonic/gin"
	json "github.com/xidl/xidl/golang/xidl-go-codec"
)

// MultipartForm stores buffered multipart/form-data parts indexed by field name.
type MultipartForm struct {
	parts map[string][][]byte
}

// ParseMultipart reads all parts from a multipart/form-data HTTP request.
func ParseMultipart(r *http.Request) (*MultipartForm, error) {
	reader, err := r.MultipartReader()
	if err != nil {
		return nil, fmt.Errorf("invalid multipart/form-data request: %w", err)
	}
	parts := make(map[string][][]byte)
	for {
		part, err := reader.NextPart()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			return nil, fmt.Errorf("read multipart part failed: %w", err)
		}
		name := part.FormName()
		data, readErr := io.ReadAll(part)
		_ = part.Close()
		if readErr != nil {
			return nil, fmt.Errorf("read multipart field %q failed: %w", name, readErr)
		}
		if name == "" {
			return nil, errors.New("multipart field is missing Content-Disposition name")
		}
		parts[name] = append(parts[name], data)
	}
	return &MultipartForm{parts: parts}, nil
}

// GinParseMultipart parses a multipart/form-data request from a Gin context.
func GinParseMultipart(c *gin.Context) (*MultipartForm, error) {
	return ParseMultipart(c.Request)
}

func (f *MultipartForm) single(name string, required bool) ([]byte, bool, error) {
	items := f.parts[name]
	if len(items) == 0 {
		if required {
			return nil, false, fmt.Errorf("missing multipart field %q", name)
		}
		return nil, false, nil
	}
	if len(items) > 1 {
		return nil, false, fmt.Errorf("duplicate multipart field %q", name)
	}
	return items[0], true, nil
}

// Binary decodes a required binary part into a byte slice pointer.
func (f *MultipartForm) Binary(name string, dst any) error {
	raw, _, err := f.single(name, true)
	if err != nil {
		return err
	}
	return assignByteSlice(dst, raw)
}

// OptionalBinary decodes an optional binary part into a pointer to a byte slice pointer.
func (f *MultipartForm) OptionalBinary(name string, dst any) error {
	raw, ok, err := f.single(name, false)
	if err != nil || !ok {
		return err
	}
	return assignByteSlice(dst, raw)
}

// BinaryList decodes repeated binary parts into a slice of byte slices.
func (f *MultipartForm) BinaryList(name string, dst any) error {
	return assignByteSliceList(dst, f.parts[name])
}

// OptionalBinaryList decodes optional repeated binary parts; absence leaves dst nil.
func (f *MultipartForm) OptionalBinaryList(name string, dst any) error {
	items, ok := f.parts[name]
	if !ok {
		return nil
	}
	return assignByteSliceList(dst, items)
}

// Text decodes a required UTF-8 plain text part into a scalar or enum pointer.
func (f *MultipartForm) Text(name string, dst any) error {
	raw, _, err := f.single(name, true)
	if err != nil {
		return err
	}
	return decodeMultipartText(name, raw, dst)
}

// OptionalText decodes an optional UTF-8 plain text part into a scalar pointer.
func (f *MultipartForm) OptionalText(name string, dst any) error {
	raw, ok, err := f.single(name, false)
	if err != nil || !ok {
		return err
	}
	return decodeMultipartText(name, raw, dst)
}

// TextList decodes repeated UTF-8 plain text parts into a slice of scalars or enums.
func (f *MultipartForm) TextList(name string, dst any) error {
	return decodeMultipartTextList(name, f.parts[name], dst)
}

// OptionalTextList decodes optional repeated UTF-8 plain text parts; absence leaves dst nil.
func (f *MultipartForm) OptionalTextList(name string, dst any) error {
	items, ok := f.parts[name]
	if !ok {
		return nil
	}
	return decodeMultipartTextList(name, items, dst)
}

// JSON decodes a required JSON-encoded part using xidl-go-codec.
func (f *MultipartForm) JSON(name string, dst any) error {
	raw, _, err := f.single(name, true)
	if err != nil {
		return err
	}
	return decodeMultipartJSON(name, raw, dst)
}

// OptionalJSON decodes an optional JSON-encoded part using xidl-go-codec.
func (f *MultipartForm) OptionalJSON(name string, dst any) error {
	raw, ok, err := f.single(name, false)
	if err != nil || !ok {
		return err
	}
	return decodeMultipartJSON(name, raw, dst)
}

func assignByteSliceList(dst any, items [][]byte) error {
	rv := reflect.ValueOf(dst)
	if rv.Kind() != reflect.Pointer || rv.IsNil() {
		return errors.New("multipart binary list decoding requires non-nil pointer")
	}
	target := rv.Elem()
	for target.Kind() == reflect.Pointer {
		if target.IsNil() {
			target.Set(reflect.New(target.Type().Elem()))
		}
		target = target.Elem()
	}
	if target.Kind() != reflect.Slice ||
		target.Type().Elem().Kind() != reflect.Slice ||
		target.Type().Elem().Elem().Kind() != reflect.Uint8 {
		return errors.New("multipart binary list decoding requires slice of byte slices")
	}
	out := reflect.MakeSlice(target.Type(), len(items), len(items))
	for i, item := range items {
		copied := make([]byte, len(item))
		copy(copied, item)
		out.Index(i).SetBytes(copied)
	}
	target.Set(out)
	return nil
}

func decodeMultipartText(name string, raw []byte, dst any) error {
	if !utf8.Valid(raw) {
		return fmt.Errorf("multipart field %q is not valid UTF-8", name)
	}
	if err := ParseText(string(raw), dst); err != nil {
		return fmt.Errorf("multipart field %q: %w", name, err)
	}
	return validateFiniteFloats(name, reflect.ValueOf(dst))
}

func decodeMultipartTextList(name string, items [][]byte, dst any) error {
	if len(items) == 0 {
		target, err := textDestination(dst)
		if err != nil {
			return err
		}
		if target.Kind() == reflect.Slice {
			target.Set(reflect.MakeSlice(target.Type(), 0, 0))
		}
		return nil
	}
	values := make([]string, len(items))
	for i, item := range items {
		if !utf8.Valid(item) {
			return fmt.Errorf("multipart field %q is not valid UTF-8", name)
		}
		values[i] = string(item)
	}
	if err := ParseTextValues(values, dst); err != nil {
		return fmt.Errorf("multipart field %q: %w", name, err)
	}
	return validateFiniteFloats(name, reflect.ValueOf(dst))
}

func decodeMultipartJSON(name string, raw []byte, dst any) error {
	rv := reflect.ValueOf(dst)
	if rv.Kind() != reflect.Pointer || rv.IsNil() {
		return errors.New("multipart JSON decoding requires non-nil pointer")
	}
	if rv.Elem().Kind() == reflect.Pointer {
		elem := reflect.New(rv.Elem().Type().Elem())
		if err := json.Unmarshal(raw, elem.Interface()); err != nil {
			return fmt.Errorf("multipart field %q: %w", name, err)
		}
		rv.Elem().Set(elem)
		return nil
	}
	if err := json.Unmarshal(raw, dst); err != nil {
		return fmt.Errorf("multipart field %q: %w", name, err)
	}
	return nil
}

func validateFiniteFloats(name string, rv reflect.Value) error {
	if !rv.IsValid() {
		return nil
	}
	for rv.Kind() == reflect.Pointer {
		if rv.IsNil() {
			return nil
		}
		rv = rv.Elem()
	}
	switch rv.Kind() {
	case reflect.Float32, reflect.Float64:
		v := rv.Float()
		if math.IsNaN(v) || math.IsInf(v, 0) {
			return fmt.Errorf("non-finite value for multipart field %q", name)
		}
	case reflect.Slice, reflect.Array:
		for i := 0; i < rv.Len(); i++ {
			if err := validateFiniteFloats(name, rv.Index(i)); err != nil {
				return err
			}
		}
	}
	return nil
}
