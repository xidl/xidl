package xidlgorest

import (
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"strconv"
	"strings"

	json "github.com/xidl/xidl/golang/xidl-go-codec"
)

type DeprecatedInfo struct {
	Deprecated bool
	Since      string
	After      string
	Note       string
}

type HttpError struct {
	Status  int
	Code    int
	Message string
}

func (e *HttpError) Error() string {
	return e.Message
}

func NewHttpError(status int, message string) *HttpError {
	return &HttpError{Status: status, Code: status, Message: message}
}

func WriteJSONError(w http.ResponseWriter, status int, code int, message string) {
	writeJSONError(w, status, code, message)
}

func writeJSONError(w http.ResponseWriter, status int, code int, message string) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(map[string]any{
		"code": code,
		"msg":  message,
	})
}

func DecodeBody(r *http.Request, mime string, dst any) error {
	codec := MustCodecForMime(mime)
	return codec.Decode(r.Body, dst)
}

func EncodeBody(w http.ResponseWriter, mime string, value any) error {
	codec := MustCodecForMime(mime)
	w.Header().Set("Content-Type", codec.ContentType())
	return codec.Encode(w, value)
}

// mediaRangeMatches reports whether an Accept media range (for example
// "application/*" or "*/*") matches the required media type mime (for example
// "application/json"). Wildcards are honored in both the type and subtype
// positions, and comparison is case-insensitive.
func mediaRangeMatches(mediaRange, mime string) bool {
	rangeSlash := strings.IndexByte(mediaRange, '/')
	if rangeSlash < 0 {
		return false
	}
	mimeSlash := strings.IndexByte(mime, '/')
	if mimeSlash < 0 {
		return false
	}
	rangeType, rangeSubtype := mediaRange[:rangeSlash], mediaRange[rangeSlash+1:]
	mimeType, mimeSubtype := mime[:mimeSlash], mime[mimeSlash+1:]
	if rangeType != "*" && !strings.EqualFold(rangeType, mimeType) {
		return false
	}
	if rangeSubtype != "*" && !strings.EqualFold(rangeSubtype, mimeSubtype) {
		return false
	}
	return true
}

func RequireAccept(r *http.Request, mime string) error {
	if mime == "" {
		return nil
	}
	accept := r.Header.Get("Accept")
	if accept == "" {
		return nil
	}
	bestSpecificity := -1
	bestQuality := 0.0
	parts := strings.Split(accept, ",")
	for _, part := range parts {
		segments := strings.Split(part, ";")
		mediaType := strings.TrimSpace(segments[0])
		if !mediaRangeMatches(mediaType, mime) {
			continue
		}
		quality := 1.0
		for _, parameter := range segments[1:] {
			name, value, ok := strings.Cut(strings.TrimSpace(parameter), "=")
			if !ok || !strings.EqualFold(strings.TrimSpace(name), "q") {
				continue
			}
			parsed, err := strconv.ParseFloat(strings.Trim(strings.TrimSpace(value), `"`), 64)
			if err != nil || parsed < 0 {
				quality = 0
			} else if parsed > 1 {
				quality = 1
			} else {
				quality = parsed
			}
		}
		specificity := mediaRangeSpecificity(mediaType)
		if specificity > bestSpecificity ||
			(specificity == bestSpecificity && quality > bestQuality) {
			bestSpecificity = specificity
			bestQuality = quality
		}
	}
	if bestSpecificity >= 0 && bestQuality > 0 {
		return nil
	}
	return NewHttpError(http.StatusNotAcceptable, fmt.Sprintf("accept %q does not include %q", accept, mime))
}

func mediaRangeSpecificity(mediaRange string) int {
	separator := strings.IndexByte(mediaRange, '/')
	if separator < 0 {
		return -1
	}
	mediaType, mediaSubtype := mediaRange[:separator], mediaRange[separator+1:]
	switch {
	case mediaType != "*" && mediaSubtype != "*":
		return 2
	case mediaType != "*":
		return 1
	default:
		return 0
	}
}

func RequireContentType(r *http.Request, mime string) error {
	if mime == "" {
		return nil
	}
	contentType := r.Header.Get("Content-Type")
	if contentType == "" {
		return NewHttpError(http.StatusUnsupportedMediaType, fmt.Sprintf("missing content type %q", mime))
	}
	mediaType := strings.TrimSpace(strings.Split(contentType, ";")[0])
	if !strings.EqualFold(mediaType, mime) {
		return NewHttpError(http.StatusUnsupportedMediaType, fmt.Sprintf("content type %q does not match %q", mediaType, mime))
	}
	return nil
}

func ParseString(value string) (string, error) {
	if value == "" {
		return "", errors.New("missing string value")
	}
	return value, nil
}

func ParseOptionalString(value string) *string {
	if value == "" {
		return nil
	}
	copy := value
	return &copy
}

func ParseBool(value string) (bool, error) {
	if value == "true" {
		return true, nil
	}
	if value == "false" {
		return false, nil
	}
	return false, errors.New("HTTP boolean requires true or false")
}

func ParseUint32(value string) (uint32, error) {
	parsed, err := strconv.ParseUint(value, 10, 32)
	return uint32(parsed), err
}

func ParseInt32(value string) (int32, error) {
	parsed, err := strconv.ParseInt(value, 10, 32)
	return int32(parsed), err
}

func ParseUint64(value string) (uint64, error) {
	return strconv.ParseUint(value, 10, 64)
}

func ParseInt64(value string) (int64, error) {
	return strconv.ParseInt(value, 10, 64)
}

func PathString(r *http.Request, key string) (string, error) {
	return ParseString(r.PathValue(key))
}

func QueryString(values url.Values, key string) (string, error) {
	items := values[key]
	if len(items) == 0 {
		return "", fmt.Errorf("HTTP query %q is required", key)
	}
	return items[0], nil
}

func QueryOptionalString(values url.Values, key string) *string {
	return ParseOptionalString(values.Get(key))
}

func HeaderString(h http.Header, key string) (string, error) {
	items := h.Values(key)
	if len(items) == 0 {
		return "", fmt.Errorf("HTTP header %q is required", key)
	}
	return items[0], nil
}

func HeaderStrings(h http.Header, key string) []string {
	return h.Values(key)
}

func CookieString(r *http.Request, key string) (string, error) {
	cookie, err := r.Cookie(key)
	if err != nil {
		return "", err
	}
	return DecodeCookieValue(cookie.Value)
}

// EncodeCookieValue preserves arbitrary version values in an HTTP cookie.
func EncodeCookieValue(value string) string {
	return strings.ReplaceAll(url.QueryEscape(value), "+", "%20")
}

func FormatString(value string) string {
	return value
}

func FormatBool(value bool) string {
	return strconv.FormatBool(value)
}

func FormatUint32(value uint32) string {
	return strconv.FormatUint(uint64(value), 10)
}

func FormatInt32(value int32) string {
	return strconv.FormatInt(int64(value), 10)
}

func FormatUint64(value uint64) string {
	return strconv.FormatUint(value, 10)
}

func FormatInt64(value int64) string {
	return strconv.FormatInt(value, 10)
}

// PathEscapeCatchAll escapes a catch-all path value while preserving its
// embedded slash separators.
func PathEscapeCatchAll(value string) string {
	return strings.ReplaceAll(url.PathEscape(value), "%2F", "/")
}
