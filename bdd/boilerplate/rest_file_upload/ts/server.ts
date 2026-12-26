import { createServer } from 'node:http';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { createRouter } from 'xidl-typescript-server';
import {
  type FileUploads,
  FileUploadsOperations,
} from './{{MODULE_NAME}}.server.js';

function byteChecksum(data: Uint8Array): number {
  let acc = 0;
  for (let idx = 0; idx < data.byteLength; idx++) {
    acc = (acc + (idx + 1) * (data[idx] as number)) % 65521;
  }
  return acc;
}

function nestedChecksum(items: Uint8Array[]): number {
  let acc = 0;
  let pos = 1;
  for (const item of items) {
    for (let idx = 0; idx < item.byteLength; idx++) {
      acc = (acc + pos * (item[idx] as number)) % 65521;
      pos++;
    }
  }
  return acc;
}

const service: FileUploads = {
  async upload_avatar(image) {
    return {
      checksum: byteChecksum(image),
      first_byte: image[0] ?? 0,
      media_type: 'multipart',
      size: image.byteLength,
    };
  },
  async upload_bundle(
    bucket,
    title,
    visibility,
    priority,
    tags,
    content,
    attachments,
    metadata,
  ) {
    const attachment_bytes = attachments.reduce(
      (sum, item) => sum + item.byteLength,
      0,
    );
    return {
      attachment_bytes,
      attachment_checksum: nestedChecksum(attachments),
      attachment_count: attachments.length,
      author: metadata?.author ?? '',
      bucket,
      category_count: metadata?.categories.length ?? 0,
      content_checksum: byteChecksum(content),
      priority: priority ?? 0,
      size: content.byteLength,
      tag_count: tags.length,
      title,
      visibility,
    };
  },
  async upload_raw(media_type, payload) {
    return {
      checksum: byteChecksum(payload),
      first_byte: payload[0] ?? 0,
      media_type: media_type ?? '',
      size: payload.byteLength,
    };
  },
};

const handler = createRouter(Object.values(FileUploadsOperations), service);
const server = createServer(async (request, response) => {
  const init: RequestInit & { duplex: 'half' } = {
    duplex: 'half',
    headers: new Headers(
      Object.entries(request.headers).flatMap(([key, value]) =>
        value === undefined
          ? []
          : (Array.isArray(value) ? value : [value]).map(
              item => [key, item] as [string, string],
            ),
      ),
    ),
    method: request.method,
  };
  if (request.method === 'POST') {
    init.body = Readable.toWeb(request) as ReadableStream<Uint8Array>;
  }
  const result = await handler(
    new Request(`http://${request.headers.host}${request.url}`, init),
  );
  response.writeHead(result.status, Object.fromEntries(result.headers));
  if (result.body) {
    const reader = result.body.getReader();
    await pipeline(
      Readable.from(
        (async function* () {
          try {
            while (true) {
              const item = await reader.read();
              if (item.done) return;
              yield item.value;
            }
          } finally {
            await reader.cancel();
            reader.releaseLock();
          }
        })(),
      ),
      response,
    );
  } else {
    response.end();
  }
});
server.listen(Number(process.env.PORT ?? 8080), '127.0.0.1');
