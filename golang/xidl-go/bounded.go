package xidlgo

import (
	"fmt"
	json "github.com/xidl/xidl/golang/xidl-go-codec"
	"unicode/utf8"
)

// BoundExceeded reports a value whose length exceeds its declared IDL maximum.
type BoundExceeded struct {
	Collection string
	Actual     int
	Maximum    int
}

func (e BoundExceeded) Error() string {
	return fmt.Sprintf("%s length %d exceeds maximum %d", e.Collection, e.Actual, e.Maximum)
}

// Bound encodes an inclusive IDL maximum length at the Go type level.
type Bound interface {
	Max() int
}

// D0 represents decimal digit 0 in a type-level bound.
type D0 struct{}

func (D0) Max() int { return 0 }

// D1 represents decimal digit 1 in a type-level bound.
type D1 struct{}

func (D1) Max() int { return 1 }

// D2 represents decimal digit 2 in a type-level bound.
type D2 struct{}

func (D2) Max() int { return 2 }

// D3 represents decimal digit 3 in a type-level bound.
type D3 struct{}

func (D3) Max() int { return 3 }

// D4 represents decimal digit 4 in a type-level bound.
type D4 struct{}

func (D4) Max() int { return 4 }

// D5 represents decimal digit 5 in a type-level bound.
type D5 struct{}

func (D5) Max() int { return 5 }

// D6 represents decimal digit 6 in a type-level bound.
type D6 struct{}

func (D6) Max() int { return 6 }

// D7 represents decimal digit 7 in a type-level bound.
type D7 struct{}

func (D7) Max() int { return 7 }

// D8 represents decimal digit 8 in a type-level bound.
type D8 struct{}

func (D8) Max() int { return 8 }

// D9 represents decimal digit 9 in a type-level bound.
type D9 struct{}

func (D9) Max() int { return 9 }

// N combines a decimal prefix bound and trailing digit into prefix*10 + digit.
type N[Prefix Bound, Digit Bound] struct{}

func (N[Prefix, Digit]) Max() int {
	var prefix Prefix
	var digit Digit
	return prefix.Max()*10 + digit.Max()
}

// BoundedString is a UTF-8 string containing at most B.Max() Unicode scalar values.
type BoundedString[B Bound] string

// NewBoundedString validates value against B and constructs a BoundedString.
func NewBoundedString[B Bound](value string) (BoundedString[B], error) {
	candidate := BoundedString[B](value)
	if err := candidate.Validate(); err != nil {
		return "", err
	}
	return candidate, nil
}

// Max returns the inclusive Unicode scalar value limit for this string type.
func (BoundedString[B]) Max() int {
	var bound B
	return bound.Max()
}

// String returns the underlying Go string.
func (s BoundedString[B]) String() string {
	return string(s)
}

// Validate checks that s is valid UTF-8 within its declared Unicode scalar limit.
func (s BoundedString[B]) Validate() error {
	if !utf8.ValidString(string(s)) {
		return fmt.Errorf("xidl string: invalid UTF-8")
	}
	actual := utf8.RuneCountInString(string(s))
	maximum := s.Max()
	if actual > maximum {
		return BoundExceeded{
			Collection: "string",
			Actual:     actual,
			Maximum:    maximum,
		}
	}
	return nil
}

// MarshalText encodes the string after enforcing its declared maximum length.
func (s BoundedString[B]) MarshalText() ([]byte, error) {
	if err := s.Validate(); err != nil {
		return nil, err
	}
	return []byte(s), nil
}

// UnmarshalText decodes valid UTF-8 text whose Unicode scalar count fits within B.
func (s *BoundedString[B]) UnmarshalText(data []byte) error {
	if !utf8.Valid(data) {
		return fmt.Errorf("xidl string: invalid UTF-8")
	}
	candidate := BoundedString[B](data)
	if err := candidate.Validate(); err != nil {
		return err
	}
	*s = candidate
	return nil
}

// MarshalJSON encodes the string as JSON after enforcing its declared maximum length.
func (s BoundedString[B]) MarshalJSON() ([]byte, error) {
	if err := s.Validate(); err != nil {
		return nil, err
	}
	return json.Marshal(string(s))
}

// UnmarshalJSON rejects non-strings and strings exceeding B Unicode scalar values.
func (s *BoundedString[B]) UnmarshalJSON(data []byte) error {
	var text string
	if err := json.Unmarshal(data, &text); err != nil {
		return fmt.Errorf("xidl string: %w", err)
	}
	return s.UnmarshalText([]byte(text))
}
