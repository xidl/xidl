package xidlgorest

import (
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestUnauthorizedSanitizesBasicRealm(t *testing.T) {
	recorder := httptest.NewRecorder()
	Unauthorized(recorder, []SecurityRequirement{{
		Kind:  SecurityBasic,
		Realm: "prod\\realm\"\n",
	}})

	if value := recorder.Header().Get("WWW-Authenticate"); value != `Basic realm="prodrealm"` {
		t.Fatalf("realm header: %q", value)
	}
}

func TestUnauthorizedDefaultsEmptySanitizedRealm(t *testing.T) {
	recorder := httptest.NewRecorder()
	Unauthorized(recorder, []SecurityRequirement{{
		Kind:  SecurityBasic,
		Realm: "\"\\\n",
	}})

	if value := recorder.Header().Get("WWW-Authenticate"); value != `Basic realm="xidl"` {
		t.Fatalf("realm header: %q", value)
	}
	if recorder.Code != http.StatusUnauthorized {
		t.Fatalf("status: %d", recorder.Code)
	}
}
