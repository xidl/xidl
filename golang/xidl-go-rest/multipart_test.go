package xidlgorest

import (
	"bytes"
	"net/http"
	"net/http/httptest"
	"reflect"
	"strings"
	"testing"
)

type multipartMeta struct {
	Author string   `xjson:"author"`
	Tags   []string `xjson:"tags"`
}

func mustNoErr(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func mustErrContains(t *testing.T, err error, substr string) {
	t.Helper()
	if err == nil {
		t.Fatalf("expected error containing %q, got nil", substr)
	}
	if !strings.Contains(err.Error(), substr) {
		t.Fatalf("expected error containing %q, got %q", substr, err.Error())
	}
}

func TestOctetStreamCodecRoundTripAndEdgeCases(t *testing.T) {
	codec := MustCodecForMime("application/octet-stream")
	if codec.ContentType() != "application/octet-stream" {
		t.Fatalf("unexpected content type: %q", codec.ContentType())
	}
	for _, input := range [][]byte{{0, 1, 2, 255}, {}, nil} {
		var buf bytes.Buffer
		mustNoErr(t, codec.Encode(&buf, input))
		var decoded []uint8
		mustNoErr(t, codec.Decode(&buf, &decoded))
		if !bytes.Equal(decoded, input) {
			t.Fatalf("decoded mismatch: got %v want %v", decoded, input)
		}
	}
	var badBuf bytes.Buffer
	mustErrContains(t, codec.Encode(&badBuf, 123), "byte slice")
	var notBytes string
	mustErrContains(t, codec.Decode(bytes.NewReader([]byte{1}), &notBytes), "byte slice")
}

func TestMultipartRoundTripAndOptionalDefaults(t *testing.T) {
	builder := NewMultipartBuilder()
	note := "urgent"
	optFile := []uint8{9, 8, 7}
	optFiles := [][]uint8{{1}, {2, 3}}
	optTags := []string{"x", "y"}
	meta := multipartMeta{Author: "alice", Tags: []string{"doc"}}

	mustNoErr(t, builder.AddText("title", "report"))
	mustNoErr(t, builder.AddText("count", uint32(7)))
	mustNoErr(t, builder.AddOptionalText("note", &note))
	mustNoErr(t, builder.AddOptionalText("absent_text", (*string)(nil)))
	mustNoErr(t, builder.AddTextList("labels", []string{"a", "b"}))
	mustNoErr(t, builder.AddOptionalTextList("opt_labels", &optTags))
	mustNoErr(t, builder.AddOptionalTextList("absent_labels", (*[]string)(nil)))
	mustNoErr(t, builder.AddBinary("file", []uint8{0, 1, 255}))
	mustNoErr(t, builder.AddOptionalBinary("opt_file", &optFile))
	mustNoErr(t, builder.AddOptionalBinary("absent_file", (*[]uint8)(nil)))
	mustNoErr(t, builder.AddBinaryList("files", [][]uint8{{4, 5}, {6}}))
	mustNoErr(t, builder.AddOptionalBinaryList("opt_files", &optFiles))
	mustNoErr(t, builder.AddOptionalBinaryList("absent_files", (*[][]uint8)(nil)))
	mustNoErr(t, builder.AddJSON("meta", meta))
	mustNoErr(t, builder.AddOptionalJSON("opt_meta", &meta))
	mustNoErr(t, builder.AddOptionalJSON("absent_meta", (*multipartMeta)(nil)))

	contentType, body, err := builder.Finish()
	mustNoErr(t, err)

	req := httptest.NewRequest(http.MethodPost, "/upload", body)
	req.Header.Set("Content-Type", contentType)
	mustNoErr(t, RequireContentType(req, "multipart/form-data"))

	form, err := ParseMultipart(req)
	mustNoErr(t, err)

	var title string
	var count uint32
	var decodedNote, absentText *string
	var labels, emptyLabels []string
	var decodedOptLabels, absentOptLabels *[]string
	var file []uint8
	var decodedOptFile, absentFile *[]uint8
	var files, emptyFiles [][]uint8
	var decodedOptFiles, absentOptFiles *[][]uint8
	var decodedMeta multipartMeta
	var decodedOptMeta, absentMeta *multipartMeta

	mustNoErr(t, form.Text("title", &title))
	if title != "report" {
		t.Fatalf("title mismatch: %q", title)
	}
	mustNoErr(t, form.Text("count", &count))
	if count != 7 {
		t.Fatalf("count mismatch: %d", count)
	}
	mustNoErr(t, form.OptionalText("note", &decodedNote))
	if decodedNote == nil || *decodedNote != "urgent" {
		t.Fatalf("note mismatch: %v", decodedNote)
	}
	mustNoErr(t, form.OptionalText("absent_text", &absentText))
	if absentText != nil {
		t.Fatalf("absent_text expected nil, got %v", absentText)
	}
	mustNoErr(t, form.TextList("labels", &labels))
	if !reflect.DeepEqual(labels, []string{"a", "b"}) {
		t.Fatalf("labels mismatch: %v", labels)
	}
	mustNoErr(t, form.TextList("empty_labels", &emptyLabels))
	if emptyLabels == nil || len(emptyLabels) != 0 {
		t.Fatalf("empty_labels expected non-nil empty slice, got %#v", emptyLabels)
	}
	mustNoErr(t, form.OptionalTextList("opt_labels", &decodedOptLabels))
	if decodedOptLabels == nil || !reflect.DeepEqual(*decodedOptLabels, optTags) {
		t.Fatalf("opt_labels mismatch: %v", decodedOptLabels)
	}
	mustNoErr(t, form.OptionalTextList("absent_labels", &absentOptLabels))
	if absentOptLabels != nil {
		t.Fatalf("absent_labels expected nil, got %v", absentOptLabels)
	}
	mustNoErr(t, form.Binary("file", &file))
	if !bytes.Equal(file, []byte{0, 1, 255}) {
		t.Fatalf("file mismatch: %v", file)
	}
	mustNoErr(t, form.OptionalBinary("opt_file", &decodedOptFile))
	if decodedOptFile == nil || !bytes.Equal(*decodedOptFile, optFile) {
		t.Fatalf("opt_file mismatch: %v", decodedOptFile)
	}
	mustNoErr(t, form.OptionalBinary("absent_file", &absentFile))
	if absentFile != nil {
		t.Fatalf("absent_file expected nil, got %v", absentFile)
	}
	mustNoErr(t, form.BinaryList("files", &files))
	if !reflect.DeepEqual(files, [][]uint8{{4, 5}, {6}}) {
		t.Fatalf("files mismatch: %v", files)
	}
	mustNoErr(t, form.BinaryList("empty_files", &emptyFiles))
	if emptyFiles == nil || len(emptyFiles) != 0 {
		t.Fatalf("empty_files expected non-nil empty slice, got %#v", emptyFiles)
	}
	mustNoErr(t, form.OptionalBinaryList("opt_files", &decodedOptFiles))
	if decodedOptFiles == nil || !reflect.DeepEqual(*decodedOptFiles, optFiles) {
		t.Fatalf("opt_files mismatch: %v", decodedOptFiles)
	}
	mustNoErr(t, form.OptionalBinaryList("absent_files", &absentOptFiles))
	if absentOptFiles != nil {
		t.Fatalf("absent_files expected nil, got %v", absentOptFiles)
	}
	mustNoErr(t, form.JSON("meta", &decodedMeta))
	if !reflect.DeepEqual(decodedMeta, meta) {
		t.Fatalf("meta mismatch: %+v", decodedMeta)
	}
	mustNoErr(t, form.OptionalJSON("opt_meta", &decodedOptMeta))
	if decodedOptMeta == nil || !reflect.DeepEqual(*decodedOptMeta, meta) {
		t.Fatalf("opt_meta mismatch: %+v", decodedOptMeta)
	}
	mustNoErr(t, form.OptionalJSON("absent_meta", &absentMeta))
	if absentMeta != nil {
		t.Fatalf("absent_meta expected nil, got %v", absentMeta)
	}

	var missing string
	mustErrContains(t, form.Text("missing", &missing), `missing multipart field "missing"`)
}

func TestMultipartValidationAndParserErrors(t *testing.T) {
	wrongReq := httptest.NewRequest(http.MethodPost, "/upload", strings.NewReader("{}"))
	wrongReq.Header.Set("Content-Type", "application/json")
	if err := RequireContentType(wrongReq, "multipart/form-data"); err == nil {
		t.Fatal("expected unsupported content type error")
	}
	_, err := ParseMultipart(wrongReq)
	mustErrContains(t, err, "invalid multipart/form-data request")

	badBodyReq := httptest.NewRequest(http.MethodPost, "/upload", strings.NewReader("--b\r\nbroken"))
	badBodyReq.Header.Set("Content-Type", "multipart/form-data; boundary=b")
	_, err = ParseMultipart(badBodyReq)
	mustErrContains(t, err, "read multipart")

	namelessBody := "--b\r\nContent-Disposition: form-data\r\n\r\nval\r\n--b--\r\n"
	namelessReq := httptest.NewRequest(http.MethodPost, "/upload", strings.NewReader(namelessBody))
	namelessReq.Header.Set("Content-Type", "multipart/form-data; boundary=b")
	_, err = ParseMultipart(namelessReq)
	mustErrContains(t, err, "missing Content-Disposition name")

	if got := escapeMultipartQuotes("a\"b\\c\r\n"); got != `a\"b\\c%0D%0A` {
		t.Fatalf("unexpected escaped quotes: %q", got)
	}

	builder := NewMultipartBuilder()
	mustNoErr(t, builder.AddText("dup", "a"))
	mustNoErr(t, builder.AddText("dup", "b"))
	mustNoErr(t, builder.AddBinary("bad_utf8", []byte{0xff, 0xfe}))
	mustNoErr(t, builder.AddText("bad_float", "NaN"))
	mustNoErr(t, builder.AddTextList("bad_float_list", []string{"1.5", "+Inf"}))
	mustNoErr(t, builder.AddBinaryList("bad_utf8_list", [][]byte{[]byte("ok"), {0xff}}))
	mustNoErr(t, builder.AddText("bad_json", "{broken"))
	ct, body, err := builder.Finish()
	mustNoErr(t, err)

	req := httptest.NewRequest(http.MethodPost, "/upload", body)
	req.Header.Set("Content-Type", ct)
	form, err := ParseMultipart(req)
	mustNoErr(t, err)

	var dup string
	var dupOpt *string
	var dupBin *[]uint8
	var dupMeta *multipartMeta
	mustErrContains(t, form.Text("dup", &dup), `duplicate multipart field "dup"`)
	mustErrContains(t, form.OptionalText("dup", &dupOpt), `duplicate multipart field "dup"`)
	mustErrContains(t, form.OptionalBinary("dup", &dupBin), `duplicate multipart field "dup"`)
	mustErrContains(t, form.OptionalJSON("dup", &dupMeta), `duplicate multipart field "dup"`)

	var badUTF8 string
	mustErrContains(t, form.Text("bad_utf8", &badUTF8), "not valid UTF-8")
	var badFloat float64
	mustErrContains(t, form.Text("bad_float", &badFloat), "non-finite value")
	var badFloatList []float64
	mustErrContains(t, form.TextList("bad_float_list", &badFloatList), "non-finite value")
	var badUTF8List []string
	mustErrContains(t, form.TextList("bad_utf8_list", &badUTF8List), "not valid UTF-8")

	var badMeta multipartMeta
	mustErrContains(t, form.JSON("bad_json", &badMeta), `multipart field "bad_json"`)
	var badOptMeta *multipartMeta
	mustErrContains(t, form.OptionalJSON("bad_json", &badOptMeta), `multipart field "bad_json"`)
}
