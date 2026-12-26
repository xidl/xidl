# Full multipart upload with text, enum, optional scalar, repeated text, file, repeated files, and JSON metadata.
POST {{base_url}}/v1/files/docs
[MultipartFormData]
title: Quarterly Report
visibility: PRIVATE
priority: 3
tags: finance
tags: q4
file: Hello Upload
attachments: abc
attachments: defg
metadata: {"author":"alice","categories":["ops","sec"]}
HTTP 200
[Asserts]
jsonpath "$.bucket" == "docs"
jsonpath "$.title" == "Quarterly Report"
jsonpath "$.visibility" == "PRIVATE"
jsonpath "$.priority" == 3
jsonpath "$.size" == 12
jsonpath "$.content_checksum" == 7617
jsonpath "$.attachment_count" == 2
jsonpath "$.attachment_bytes" == 7
jsonpath "$.attachment_checksum" == 2828
jsonpath "$.author" == "alice"
jsonpath "$.category_count" == 2
jsonpath "$.tag_count" == 2

# Optional multipart fields omitted and empty repeated lists default cleanly.
POST {{base_url}}/v1/files/inbox
[MultipartFormData]
title: Minimal
visibility: PUBLIC
file: ok
HTTP 200
[Asserts]
jsonpath "$.bucket" == "inbox"
jsonpath "$.title" == "Minimal"
jsonpath "$.visibility" == "PUBLIC"
jsonpath "$.priority" == 0
jsonpath "$.size" == 2
jsonpath "$.content_checksum" == 325
jsonpath "$.attachment_count" == 0
jsonpath "$.attachment_bytes" == 0
jsonpath "$.attachment_checksum" == 0
jsonpath "$.author" == ""
jsonpath "$.category_count" == 0
jsonpath "$.tag_count" == 0

# Single-parameter multipart stays a named form part.
POST {{base_url}}/v1/avatar
[MultipartFormData]
avatar: PNGDATA
HTTP 200
[Asserts]
jsonpath "$.media_type" == "multipart"
jsonpath "$.size" == 7
jsonpath "$.first_byte" == 80
jsonpath "$.checksum" == 2005

# Missing required multipart file part returns 400.
POST {{base_url}}/v1/files/docs
[MultipartFormData]
title: Missing File
visibility: PUBLIC
HTTP 400
[Asserts]
jsonpath "$.code" == 400
jsonpath "$.msg" isString

# Duplicate single multipart part returns 400.
POST {{base_url}}/v1/avatar
[MultipartFormData]
avatar: one
avatar: two
HTTP 400
[Asserts]
jsonpath "$.code" == 400
jsonpath "$.msg" isString

# Invalid JSON metadata part returns 400.
POST {{base_url}}/v1/files/docs
[MultipartFormData]
title: Bad Meta
visibility: PUBLIC
file: ok
metadata: {"author":123}
HTTP 400
[Asserts]
jsonpath "$.code" == 400
jsonpath "$.msg" isString

# Unary raw byte upload preserves explicit Content-Type across Rust, Go, and TypeScript.
POST {{base_url}}/v1/raw
Content-Type: text/markdown
```
# Guide
```
HTTP 200
[Asserts]
jsonpath "$.media_type" == "text/markdown"
jsonpath "$.size" == 8
jsonpath "$.first_byte" == 35
jsonpath "$.checksum" == 2692
