use async_trait::async_trait;

#[allow(non_camel_case_types)]
pub mod gen {
    include!("../{{MODULE_NAME}}.rs");
}

fn byte_checksum(bytes: &[u8]) -> u32 {
    bytes.iter().enumerate().fold(0u32, |acc, (idx, byte)| {
        (acc + (idx as u32 + 1) * (*byte as u32)) % 65521
    })
}

fn nested_checksum(items: &[Vec<u8>]) -> u32 {
    let mut pos = 1u32;
    let mut acc = 0u32;
    for item in items {
        for byte in item {
            acc = (acc + pos * (*byte as u32)) % 65521;
            pos += 1;
        }
    }
    acc
}

struct Uploads;

#[async_trait]
impl gen::FileUploads for Uploads {
    async fn upload_bundle(
        &self,
        bucket: String,
        title: String,
        visibility: gen::Visibility,
        priority: Option<u32>,
        tags: Vec<String>,
        content: Vec<u8>,
        attachments: Vec<Vec<u8>>,
        metadata: Option<gen::FileMetadata>,
    ) -> xidl_rust_axum::Result<gen::UploadSummary> {
        let visibility = match visibility {
            gen::Visibility::PUBLIC => "PUBLIC",
            gen::Visibility::PRIVATE => "PRIVATE",
        };
        let attachment_bytes: usize = attachments.iter().map(Vec::len).sum();
        let (author, category_count) = metadata
            .map(|m| (m.author, m.categories.len() as u32))
            .unwrap_or_default();
        Ok(gen::UploadSummary {
            bucket,
            title,
            visibility: visibility.to_string(),
            priority: priority.unwrap_or(0),
            size: content.len() as u32,
            content_checksum: byte_checksum(&content),
            attachment_count: attachments.len() as u32,
            attachment_bytes: attachment_bytes as u32,
            attachment_checksum: nested_checksum(&attachments),
            author,
            category_count,
            tag_count: tags.len() as u32,
        })
    }

    async fn upload_avatar(&self, image: Vec<u8>) -> xidl_rust_axum::Result<gen::RawUploadSummary> {
        Ok(gen::RawUploadSummary {
            media_type: "multipart".to_string(),
            size: image.len() as u32,
            first_byte: image.first().copied().unwrap_or(0) as u32,
            checksum: byte_checksum(&image),
        })
    }

    async fn upload_raw(
        &self,
        media_type: Option<String>,
        payload: Vec<u8>,
    ) -> xidl_rust_axum::Result<gen::RawUploadSummary> {
        Ok(gen::RawUploadSummary {
            media_type: media_type.unwrap_or_default(),
            size: payload.len() as u32,
            first_byte: payload.first().copied().unwrap_or(0) as u32,
            checksum: byte_checksum(&payload),
        })
    }
}

async fn sdk(base: String) -> Result<(), Box<dyn std::error::Error>> {
    let client = gen::FileUploadsClient::new(base.clone());
    let summary = client
        .upload_bundle(
            "assets".into(),
            "Quarterly Report".into(),
            gen::Visibility::PRIVATE,
            Some(5),
            vec!["finance".into(), "q4".into()],
            vec![0, 1, 2, 255, 42],
            vec![vec![10, 20], vec![30, 40, 50]],
            Some(gen::FileMetadata {
                author: "alice".into(),
                categories: vec!["ops".into(), "sec".into()],
            }),
        )
        .await?;
    assert_eq!(summary.bucket, "assets");
    assert_eq!(summary.title, "Quarterly Report");
    assert_eq!(summary.visibility, "PRIVATE");
    assert_eq!(summary.priority, 5);
    assert_eq!(summary.size, 5);
    assert_eq!(summary.content_checksum, 1238);
    assert_eq!(summary.attachment_count, 2);
    assert_eq!(summary.attachment_bytes, 5);
    assert_eq!(summary.attachment_checksum, 550);
    assert_eq!(summary.author, "alice");
    assert_eq!(summary.category_count, 2);
    assert_eq!(summary.tag_count, 2);

    let minimal = client
        .upload_bundle(
            "inbox".into(),
            "Minimal".into(),
            gen::Visibility::PUBLIC,
            None,
            vec![],
            b"ok".to_vec(),
            vec![],
            None,
        )
        .await?;
    assert_eq!(minimal.priority, 0);
    assert_eq!(minimal.content_checksum, 325);
    assert_eq!(minimal.attachment_count, 0);
    assert_eq!(minimal.attachment_checksum, 0);
    assert_eq!(minimal.author, "");
    assert_eq!(minimal.category_count, 0);
    assert_eq!(minimal.tag_count, 0);

    let avatar = client.upload_avatar(vec![0x89, b'P', b'N', b'G']).await?;
    assert_eq!(avatar.media_type, "multipart");
    assert_eq!(avatar.size, 4);
    assert_eq!(avatar.first_byte, 0x89);
    assert_eq!(avatar.checksum, 815);

    let raw = client
        .upload_raw(Some("image/png".into()), vec![0x89, 0x50, 0x4E, 0x47])
        .await?;
    assert_eq!(raw.media_type, "image/png");
    assert_eq!(raw.size, 4);
    assert_eq!(raw.first_byte, 0x89);
    assert_eq!(raw.checksum, 815);

    let raw_default = client.upload_raw(None, vec![0x00, 0xFF, 0x42]).await?;
    assert_eq!(raw_default.media_type, "application/octet-stream");
    assert_eq!(raw_default.size, 3);
    assert_eq!(raw_default.first_byte, 0x00);
    assert_eq!(raw_default.checksum, 708);

    let wrong_ct = xidl_rust_axum::reqwest::Client::new()
        .post(format!("{base}/v1/avatar"))
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await?;
    assert_eq!(wrong_ct.status().as_u16(), 415);
    let err_body: xidl_rust_axum::ErrorBody = wrong_ct.json().await?;
    assert_eq!(err_body.code, 415);
    assert!(!err_body.msg.is_empty());
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(base) = std::env::args().nth(1) {
        return sdk(base).await;
    }
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    xidl_rust_axum::Server::builder()
        .with_service(gen::FileUploadsServer::new(Uploads))
        .serve(&format!("127.0.0.1:{port}"))
        .await?;
    Ok(())
}
