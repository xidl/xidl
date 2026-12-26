package xidlgorest

import (
	"bytes"
	"fmt"
	"mime/multipart"
	"net/textproto"
	"reflect"
	"strings"

	json "github.com/xidl/xidl/golang/xidl-go-codec"
)

// MultipartBuilder encodes typed multipart/form-data requests for generated clients.
type MultipartBuilder struct {
	buf    bytes.Buffer
	writer *multipart.Writer
}

// NewMultipartBuilder creates an empty multipart/form-data request builder.
func NewMultipartBuilder() *MultipartBuilder {
	b := &MultipartBuilder{}
	b.writer = multipart.NewWriter(&b.buf)
	return b
}

// AddBinary appends a binary part with Content-Type application/octet-stream.
func (b *MultipartBuilder) AddBinary(name string, value any) error {
	data, ok, err := extractByteSlice(reflect.ValueOf(value))
	if err != nil {
		return fmt.Errorf("multipart field %q: %w", name, err)
	}
	if !ok {
		data = nil
	}
	header := make(textproto.MIMEHeader)
	escaped := escapeMultipartQuotes(name)
	header.Set("Content-Disposition", fmt.Sprintf(`form-data; name="%s"; filename="%s"`, escaped, escaped))
	header.Set("Content-Type", "application/octet-stream")
	part, err := b.writer.CreatePart(header)
	if err != nil {
		return err
	}
	_, err = part.Write(data)
	return err
}

// AddOptionalBinary appends a binary part when value is a non-nil pointer.
func (b *MultipartBuilder) AddOptionalBinary(name string, value any) error {
	if isNilPointer(value) {
		return nil
	}
	return b.AddBinary(name, value)
}

// AddBinaryList appends repeated binary parts from a slice of byte slices.
func (b *MultipartBuilder) AddBinaryList(name string, value any) error {
	rv := reflect.ValueOf(value)
	for rv.Kind() == reflect.Pointer {
		if rv.IsNil() {
			return nil
		}
		rv = rv.Elem()
	}
	if rv.Kind() != reflect.Slice {
		return fmt.Errorf("multipart field %q requires a slice of byte slices", name)
	}
	for i := 0; i < rv.Len(); i++ {
		if err := b.AddBinary(name, rv.Index(i).Interface()); err != nil {
			return err
		}
	}
	return nil
}

// AddOptionalBinaryList appends repeated binary parts when value is non-nil.
func (b *MultipartBuilder) AddOptionalBinaryList(name string, value any) error {
	if isNilPointer(value) {
		return nil
	}
	return b.AddBinaryList(name, value)
}

// AddText appends one UTF-8 plain text field.
func (b *MultipartBuilder) AddText(name string, value any) error {
	encoded, err := FormatText(value)
	if err != nil {
		return fmt.Errorf("multipart field %q: %w", name, err)
	}
	return b.writer.WriteField(name, encoded)
}

// AddOptionalText appends a text field when value is a non-nil pointer.
func (b *MultipartBuilder) AddOptionalText(name string, value any) error {
	if isNilPointer(value) {
		return nil
	}
	return b.AddText(name, value)
}

// AddTextList appends one text field per element in value.
func (b *MultipartBuilder) AddTextList(name string, value any) error {
	items, err := FormatTextValues(value)
	if err != nil {
		return fmt.Errorf("multipart field %q: %w", name, err)
	}
	for _, item := range items {
		if err := b.writer.WriteField(name, item); err != nil {
			return err
		}
	}
	return nil
}

// AddOptionalTextList appends repeated text fields when value is non-nil.
func (b *MultipartBuilder) AddOptionalTextList(name string, value any) error {
	if isNilPointer(value) {
		return nil
	}
	return b.AddTextList(name, value)
}

// AddJSON appends a JSON-encoded part with Content-Type application/json.
func (b *MultipartBuilder) AddJSON(name string, value any) error {
	payload, err := json.Marshal(value)
	if err != nil {
		return fmt.Errorf("multipart field %q: %w", name, err)
	}
	header := make(textproto.MIMEHeader)
	header.Set("Content-Disposition", fmt.Sprintf(`form-data; name="%s"`, escapeMultipartQuotes(name)))
	header.Set("Content-Type", "application/json")
	part, err := b.writer.CreatePart(header)
	if err != nil {
		return err
	}
	_, err = part.Write(payload)
	return err
}

// AddOptionalJSON appends a JSON-encoded part when value is non-nil.
func (b *MultipartBuilder) AddOptionalJSON(name string, value any) error {
	if isNilPointer(value) {
		return nil
	}
	return b.AddJSON(name, value)
}

// Finish closes the multipart stream and returns the Content-Type header and body buffer.
func (b *MultipartBuilder) Finish() (string, *bytes.Buffer, error) {
	if err := b.writer.Close(); err != nil {
		return "", nil, err
	}
	return b.writer.FormDataContentType(), &b.buf, nil
}

func isNilPointer(value any) bool {
	if value == nil {
		return true
	}
	rv := reflect.ValueOf(value)
	return rv.Kind() == reflect.Pointer && rv.IsNil()
}

func escapeMultipartQuotes(value string) string {
	replacer := strings.NewReplacer(`\`, `\\`, `"`, `\"`, "\r", "%0D", "\n", "%0A")
	return replacer.Replace(value)
}
