package main

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"os"

	"github.com/gin-gonic/gin"
	xidlgohttp "github.com/xidl/xidl/golang/xidl-go-rest"
)

func byteChecksum(data []uint8) uint32 {
	var acc uint32
	for idx, b := range data {
		acc = (acc + uint32(idx+1)*uint32(b)) % 65521
	}
	return acc
}

func nestedChecksum(items [][]uint8) uint32 {
	var acc uint32
	var pos uint32 = 1
	for _, item := range items {
		for _, b := range item {
			acc = (acc + pos*uint32(b)) % 65521
			pos++
		}
	}
	return acc
}

type uploads struct{}

func (*uploads) UploadBundle(_ context.Context, req *FileUploadsUploadBundleRequest) (*FileUploadsUploadBundleResponse, error) {
	var priority uint32
	if req.Priority != nil {
		priority = *req.Priority
	}
	var author string
	var categoryCount uint32
	if req.Metadata != nil {
		author = req.Metadata.Author
		categoryCount = uint32(len(req.Metadata.Categories))
	}
	var attachmentBytes uint32
	for _, item := range req.Attachments {
		attachmentBytes += uint32(len(item))
	}
	return &FileUploadsUploadBundleResponse{
		Return: UploadSummary{
			Bucket:             req.Bucket,
			Title:              req.Title,
			Visibility:         string(req.Visibility),
			Priority:           priority,
			Size:               uint32(len(req.Content)),
			ContentChecksum:    byteChecksum(req.Content),
			AttachmentCount:    uint32(len(req.Attachments)),
			AttachmentBytes:    attachmentBytes,
			AttachmentChecksum: nestedChecksum(req.Attachments),
			Author:             author,
			CategoryCount:      categoryCount,
			TagCount:           uint32(len(req.Tags)),
		},
	}, nil
}

func (*uploads) UploadAvatar(_ context.Context, req *FileUploadsUploadAvatarRequest) (*FileUploadsUploadAvatarResponse, error) {
	var first uint32
	if len(req.Image) > 0 {
		first = uint32(req.Image[0])
	}
	return &FileUploadsUploadAvatarResponse{
		Return: RawUploadSummary{
			MediaType: "multipart",
			Size:      uint32(len(req.Image)),
			FirstByte: first,
			Checksum:  byteChecksum(req.Image),
		},
	}, nil
}

func (*uploads) UploadRaw(_ context.Context, req *FileUploadsUploadRawRequest) (*FileUploadsUploadRawResponse, error) {
	var mediaType string
	if req.MediaType != nil {
		mediaType = *req.MediaType
	}
	var first uint32
	if len(req.Payload) > 0 {
		first = uint32(req.Payload[0])
	}
	return &FileUploadsUploadRawResponse{
		Return: RawUploadSummary{
			MediaType: mediaType,
			Size:      uint32(len(req.Payload)),
			FirstByte: first,
			Checksum:  byteChecksum(req.Payload),
		},
	}, nil
}

func require(ok bool, reason string) {
	if !ok {
		panic(reason)
	}
}

func sdk(base string) {
	client := NewFileUploadsClient(base, nil, xidlgohttp.ClientAuth{})
	ctx := context.Background()
	priority := uint32(5)
	meta := &FileMetadata{Author: "alice", Categories: []string{"ops", "sec"}}
	summary, err := client.UploadBundle(ctx, &FileUploadsUploadBundleRequest{
		Bucket:      "assets",
		Title:       "Quarterly Report",
		Visibility:  VisibilityPRIVATE,
		Priority:    &priority,
		Tags:        []string{"finance", "q4"},
		Content:     []uint8{0, 1, 2, 255, 42},
		Attachments: [][]uint8{{10, 20}, {30, 40, 50}},
		Metadata:    meta,
	})
	if err != nil {
		panic(err)
	}
	r := summary.Return
	require(r.Bucket == "assets" && r.Title == "Quarterly Report" && r.Visibility == "PRIVATE", "bundle text fields")
	require(
		r.Priority == 5 && r.Size == 5 && r.ContentChecksum == 1238 &&
			r.AttachmentCount == 2 && r.AttachmentBytes == 5 && r.AttachmentChecksum == 550 &&
			r.Author == "alice" && r.CategoryCount == 2 && r.TagCount == 2,
		"bundle binary and json fields",
	)

	minimal, err := client.UploadBundle(ctx, &FileUploadsUploadBundleRequest{
		Bucket:     "inbox",
		Title:      "Minimal",
		Visibility: VisibilityPUBLIC,
		Content:    []uint8("ok"),
	})
	if err != nil {
		panic(err)
	}
	require(
		minimal.Return.Priority == 0 && minimal.Return.ContentChecksum == 325 &&
			minimal.Return.AttachmentCount == 0 && minimal.Return.AttachmentChecksum == 0 &&
			minimal.Return.Author == "" && minimal.Return.CategoryCount == 0 && minimal.Return.TagCount == 0,
		"optional multipart defaults",
	)

	avatar, err := client.UploadAvatar(ctx, &FileUploadsUploadAvatarRequest{
		Image: []uint8{0x89, 'P', 'N', 'G'},
	})
	if err != nil {
		panic(err)
	}
	require(
		avatar.Return.MediaType == "multipart" && avatar.Return.Size == 4 &&
			avatar.Return.FirstByte == 0x89 && avatar.Return.Checksum == 815,
		"single multipart field",
	)

	mediaType := "image/png"
	raw, err := client.UploadRaw(ctx, &FileUploadsUploadRawRequest{
		MediaType: &mediaType,
		Payload:   []uint8{0x89, 0x50, 0x4E, 0x47},
	})
	if err != nil {
		panic(err)
	}
	require(
		raw.Return.MediaType == "image/png" && raw.Return.Size == 4 &&
			raw.Return.FirstByte == 0x89 && raw.Return.Checksum == 815,
		"raw binary upload",
	)

	rawDefault, err := client.UploadRaw(ctx, &FileUploadsUploadRawRequest{
		Payload: []uint8{0x00, 0xFF, 0x42},
	})
	if err != nil {
		panic(err)
	}
	require(
		rawDefault.Return.MediaType == "application/octet-stream" && rawDefault.Return.Size == 3 &&
			rawDefault.Return.FirstByte == 0x00 && rawDefault.Return.Checksum == 708,
		"raw binary upload default content type",
	)

	resp, err := http.Post(base+"/v1/avatar", "application/json", bytes.NewReader([]byte("{}")))
	if err != nil {
		panic(err)
	}
	var errBody struct {
		Code int    `json:"code"`
		Msg  string `json:"msg"`
	}
	decodeErr := json.NewDecoder(resp.Body).Decode(&errBody)
	_ = resp.Body.Close()
	require(
		resp.StatusCode == http.StatusUnsupportedMediaType && decodeErr == nil && errBody.Code == 415 && errBody.Msg != "",
		"non-multipart content type must return 415 JSON error",
	)
}

func main() {
	if len(os.Args) > 1 {
		sdk(os.Args[1])
		return
	}
	router := gin.New()
	RegisterFileUploadsHandler(router, &uploads{})
	if err := router.Run("127.0.0.1:" + os.Getenv("PORT")); err != nil {
		panic(err)
	}
}
