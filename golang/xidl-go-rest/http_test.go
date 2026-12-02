package xidlgorest

import (
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gin-gonic/gin"
)

func TestRequireAccept(t *testing.T) {
	tests := []struct {
		name   string
		accept string
		mime   string
		wantOK bool
	}{
		{
			name:   "missing accept header",
			accept: "",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "exact application/json",
			accept: "application/json",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "star slash star",
			accept: "*/*",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "browser compound header with star slash star q param",
			accept: "text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,*/*;q=0.8",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "type wildcard token with q param",
			accept: "application/*;q=0.9",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "wildcard subtype json",
			accept: "*/json",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "case insensitive media type",
			accept: "Application/JSON",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "json with charset parameter",
			accept: "application/json;charset=utf-8",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "non matching media type",
			accept: "text/plain",
			mime:   "application/json",
			wantOK: false,
		},
		{
			name:   "compound header without wildcard or json",
			accept: "text/html,application/xhtml+xml,application/xml;q=0.9,image/webp",
			mime:   "application/json",
			wantOK: false,
		},
		{
			name:   "empty required mime always accepted",
			accept: "text/plain",
			mime:   "",
			wantOK: true,
		},
		{
			name:   "exact zero quality overrides wildcard",
			accept: "application/json;q=0, */*;q=0.8",
			mime:   "application/json",
			wantOK: false,
		},
		{
			name:   "exact positive quality overrides wildcard zero",
			accept: "application/json;q=0.8, */*;q=0",
			mime:   "application/json",
			wantOK: true,
		},
		{
			name:   "wildcard zero quality excludes unmatched type",
			accept: "text/*;q=0",
			mime:   "text/plain",
			wantOK: false,
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			req := httptest.NewRequest(http.MethodGet, "/", nil)
			if tt.accept != "" {
				req.Header.Set("Accept", tt.accept)
			}
			err := RequireAccept(req, tt.mime)
			if tt.wantOK && err != nil {
				t.Fatalf("RequireAccept(accept=%q, mime=%q) returned error: %v", tt.accept, tt.mime, err)
			}
			if !tt.wantOK && err == nil {
				t.Fatalf("RequireAccept(accept=%q, mime=%q) expected error, got nil", tt.accept, tt.mime)
			}
			if !tt.wantOK {
				var httpErr *HttpError
				if !errors.As(err, &httpErr) {
					t.Fatalf("RequireAccept(accept=%q, mime=%q) returned %T, want *HttpError", tt.accept, tt.mime, err)
				}
				if httpErr.Status != http.StatusNotAcceptable {
					t.Fatalf("RequireAccept(accept=%q, mime=%q) returned status %d, want HTTP 406", tt.accept, tt.mime, httpErr.Status)
				}
			}
		})
	}
}

func TestJSONErrorWritersUseTheSameCodec(t *testing.T) {
	standard := httptest.NewRecorder()
	WriteJSONError(standard, http.StatusConflict, http.StatusConflict, "locked")

	ginRecorder := httptest.NewRecorder()
	context, _ := gin.CreateTestContext(ginRecorder)
	context.Request = httptest.NewRequest(http.MethodGet, "/", nil)
	GinWriteJSONError(context, http.StatusConflict, http.StatusConflict, "locked")

	if standard.Code != ginRecorder.Code {
		t.Fatalf("status: net/http=%d gin=%d", standard.Code, ginRecorder.Code)
	}
	if contentType := standard.Header().Get("Content-Type"); contentType != "application/json" {
		t.Fatalf("net/http content type: %q", contentType)
	}
	if contentType := ginRecorder.Header().Get("Content-Type"); contentType != "application/json" {
		t.Fatalf("gin content type: %q", contentType)
	}
	if standard.Body.String() != ginRecorder.Body.String() {
		t.Fatalf("body mismatch: net/http=%q gin=%q", standard.Body.String(), ginRecorder.Body.String())
	}
}
