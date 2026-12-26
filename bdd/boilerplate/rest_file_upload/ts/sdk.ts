import assert from 'node:assert/strict';
import { FileUploadsClient } from './rest_file_upload.client.js';

const base = process.argv[2] as string;
const client = new FileUploadsClient(base);

const summary = await client.upload_bundle(
  'assets',
  'Quarterly Report',
  'PRIVATE',
  5,
  ['finance', 'q4'],
  new Uint8Array([0, 1, 2, 255, 42]),
  [new Uint8Array([10, 20]), new Uint8Array([30, 40, 50])],
  { author: 'alice', categories: ['ops', 'sec'] },
);
assert.deepEqual(summary, {
  attachment_bytes: 5,
  attachment_checksum: 550,
  attachment_count: 2,
  author: 'alice',
  bucket: 'assets',
  category_count: 2,
  content_checksum: 1238,
  priority: 5,
  size: 5,
  tag_count: 2,
  title: 'Quarterly Report',
  visibility: 'PRIVATE',
});

const minimal = await client.upload_bundle(
  'inbox',
  'Minimal',
  'PUBLIC',
  undefined,
  [],
  new TextEncoder().encode('ok'),
  [],
  undefined,
);
assert.deepEqual(minimal, {
  attachment_bytes: 0,
  attachment_checksum: 0,
  attachment_count: 0,
  author: '',
  bucket: 'inbox',
  category_count: 0,
  content_checksum: 325,
  priority: 0,
  size: 2,
  tag_count: 0,
  title: 'Minimal',
  visibility: 'PUBLIC',
});

const avatar = await client.upload_avatar(new Uint8Array([0x89, 80, 78, 71]));
assert.deepEqual(avatar, {
  checksum: 815,
  first_byte: 0x89,
  media_type: 'multipart',
  size: 4,
});

const raw = await client.upload_raw(
  'image/png',
  new Uint8Array([0x89, 0x50, 0x4e, 0x47]),
);
assert.deepEqual(raw, {
  checksum: 815,
  first_byte: 0x89,
  media_type: 'image/png',
  size: 4,
});

const rawDefault = await client.upload_raw(
  undefined,
  new Uint8Array([0x00, 0xff, 0x42]),
);
assert.deepEqual(rawDefault, {
  checksum: 708,
  first_byte: 0x00,
  media_type: 'application/octet-stream',
  size: 3,
});

const wrongCt = await fetch(`${base}/v1/avatar`, {
  body: '{}',
  headers: { 'Content-Type': 'application/json' },
  method: 'POST',
});
assert.equal(wrongCt.status, 415);
const wrongCtBody = (await wrongCt.json()) as { code: number; msg: string };
assert.equal(wrongCtBody.code, 415);
assert.equal(typeof wrongCtBody.msg, 'string');
assert.ok(wrongCtBody.msg.length > 0);
