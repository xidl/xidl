import assert from 'node:assert/strict';
import test from 'node:test';
import { z } from 'zod';

import { createRouter, defineOperation } from '../src/index.js';

interface UploadServer {
  upload(
    title: string,
    tags: string[],
    optTags: string[] | undefined,
    content: Uint8Array,
    files: Uint8Array[],
    optFiles: Uint8Array[] | undefined,
    meta: { author: string } | undefined,
  ): {
    contentBytes: number[];
    filesBytes: number[][];
    metaAuthor: string | null;
    optFilesCount: number | null;
    optTags: string[] | null;
    tags: string[];
    title: string;
  };
  uploadAvatar(image: Uint8Array): { bytes: number[] };
  uploadRaw(payload: Uint8Array): { bytes: number[] };
}

const uploadOperation = defineOperation<UploadServer, 'upload'>({
  handler: 'upload',
  method: 'POST',
  path: '/upload',
  request: {
    args: ['title', 'tags', 'optTags', 'content', 'files', 'optFiles', 'meta'],
    body: {
      contentType: 'multipart/form-data',
      fields: [
        { key: 'title', partKind: 'text', wireName: 'title' },
        { key: 'tags', partKind: 'text_list', wireName: 'tags' },
        {
          key: 'optTags',
          optional: true,
          partKind: 'text_list',
          wireName: 'opt_tags',
        },
        { key: 'content', partKind: 'binary', wireName: 'file' },
        { key: 'files', partKind: 'binary_list', wireName: 'files' },
        {
          key: 'optFiles',
          optional: true,
          partKind: 'binary_list',
          wireName: 'opt_files',
        },
        { key: 'meta', optional: true, partKind: 'json', wireName: 'meta' },
      ],
      kind: 'value',
    },
    cookies: [],
    headers: [],
    kind: 'object',
    path: [],
    query: [],
    schema: z.object({
      content: z.instanceof(Uint8Array),
      files: z.array(z.instanceof(Uint8Array)),
      meta: z.object({ author: z.string() }).optional(),
      optFiles: z.array(z.instanceof(Uint8Array)).optional(),
      optTags: z.array(z.string()).optional(),
      tags: z.array(z.string()),
      title: z.string(),
    }),
  },
  response: {
    bodyFields: [{ key: 'return', wireName: 'return' }],
    bodyMode: 'return',
    contentType: 'application/json',
    cookies: [],
    headers: [],
    status: 200,
    stream: false,
  },
  security: [],
});

const uploadAvatarOperation = defineOperation<UploadServer, 'uploadAvatar'>({
  handler: 'uploadAvatar',
  method: 'POST',
  path: '/avatar',
  request: {
    args: ['image'],
    body: {
      contentType: 'multipart/form-data',
      fields: [{ key: 'image', partKind: 'binary', wireName: 'avatar' }],
      kind: 'value',
    },
    cookies: [],
    headers: [],
    kind: 'object',
    path: [],
    query: [],
    schema: z.object({ image: z.instanceof(Uint8Array) }),
  },
  response: {
    bodyFields: [{ key: 'return', wireName: 'return' }],
    bodyMode: 'return',
    contentType: 'application/json',
    cookies: [],
    headers: [],
    status: 200,
    stream: false,
  },
  security: [],
});

const uploadRawOperation = defineOperation<UploadServer, 'uploadRaw'>({
  handler: 'uploadRaw',
  method: 'POST',
  path: '/raw',
  request: {
    args: ['payload'],
    body: {
      contentType: 'application/octet-stream',
      fields: [{ key: 'payload', wireName: 'payload' }],
      kind: 'value',
      singleKey: 'payload',
    },
    cookies: [],
    headers: [],
    kind: 'object',
    path: [],
    query: [],
    schema: z.object({ payload: z.instanceof(Uint8Array) }),
  },
  response: {
    bodyFields: [{ key: 'return', wireName: 'return' }],
    bodyMode: 'return',
    contentType: 'application/json',
    cookies: [],
    headers: [],
    status: 200,
    stream: false,
  },
  security: [],
});

const uploadRouter = createRouter(
  [uploadOperation, uploadAvatarOperation, uploadRawOperation],
  {
    upload(title, tags, optTags, content, files, optFiles, meta) {
      return {
        contentBytes: Array.from(content),
        filesBytes: files.map(item => Array.from(item)),
        metaAuthor: meta?.author ?? null,
        optFilesCount: optFiles ? optFiles.length : null,
        optTags: optTags ?? null,
        tags,
        title,
      };
    },
    uploadAvatar(image) {
      return { bytes: Array.from(image) };
    },
    uploadRaw(payload) {
      return { bytes: Array.from(payload) };
    },
  },
);

test('createRouter decodes multipart binary, list, text, and json parts', async () => {
  const form = new FormData();
  form.append('title', 'report');
  form.append('tags', 'alpha');
  form.append('tags', 'beta');
  form.append('opt_tags', 'gamma');
  form.append('file', new Blob([new Uint8Array([0, 1, 255])]), 'file');
  form.append('files', new Blob([new Uint8Array([10])]), 'files');
  form.append('files', new Blob([new Uint8Array([20, 30])]), 'files');
  form.append('opt_files', new Blob([new Uint8Array([40])]), 'opt_files');
  form.append(
    'meta',
    new Blob(['{"author":"alice"}'], { type: 'application/json' }),
  );

  const response = await uploadRouter(
    new Request('http://localhost/upload', { body: form, method: 'POST' }),
  );
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    contentBytes: [0, 1, 255],
    filesBytes: [[10], [20, 30]],
    metaAuthor: 'alice',
    optFilesCount: 1,
    optTags: ['gamma'],
    tags: ['alpha', 'beta'],
    title: 'report',
  });
});

test('createRouter defaults absent required lists and keeps optional multipart parts undefined', async () => {
  const form = new FormData();
  form.append('title', 'minimal');
  form.append('file', new Blob([new Uint8Array([7, 8])]), 'file');

  const response = await uploadRouter(
    new Request('http://localhost/upload', { body: form, method: 'POST' }),
  );
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    contentBytes: [7, 8],
    filesBytes: [],
    metaAuthor: null,
    optFilesCount: null,
    optTags: null,
    tags: [],
    title: 'minimal',
  });
});

test('createRouter keeps single-part multipart named and allows arbitrary Content-Type on unary raw bytes', async () => {
  const avatarForm = new FormData();
  avatarForm.append('avatar', new Blob([new Uint8Array([137, 80, 78, 71])]));
  const avatarResp = await uploadRouter(
    new Request('http://localhost/avatar', {
      body: avatarForm,
      method: 'POST',
    }),
  );
  assert.equal(avatarResp.status, 200);
  assert.deepEqual(await avatarResp.json(), { bytes: [137, 80, 78, 71] });

  const rawResp = await uploadRouter(
    new Request('http://localhost/raw', {
      body: new Uint8Array([35, 32, 72, 105]),
      headers: { 'Content-Type': 'text/markdown' },
      method: 'POST',
    }),
  );
  assert.equal(rawResp.status, 200);
  assert.deepEqual(await rawResp.json(), { bytes: [35, 32, 72, 105] });
});

test('createRouter rejects wrong content type, duplicates, missing fields, invalid UTF-8, invalid JSON, and malformed multipart', async () => {
  const wrongCt = await uploadRouter(
    new Request('http://localhost/upload', {
      body: '{}',
      headers: { 'Content-Type': 'application/json' },
      method: 'POST',
    }),
  );
  assert.equal(wrongCt.status, 415);
  assert.deepEqual(await wrongCt.json(), {
    code: 415,
    msg: 'unsupported request content type: application/json',
  });

  const dupTitle = new FormData();
  dupTitle.append('title', 'a');
  dupTitle.append('title', 'b');
  dupTitle.append('file', new Blob([new Uint8Array([1])]));
  const dupTitleResp = await uploadRouter(
    new Request('http://localhost/upload', { body: dupTitle, method: 'POST' }),
  );
  assert.equal(dupTitleResp.status, 400);
  assert.deepEqual(await dupTitleResp.json(), {
    code: 400,
    msg: 'duplicate multipart field title',
  });

  const dupFile = new FormData();
  dupFile.append('title', 'ok');
  dupFile.append('file', new Blob([new Uint8Array([1])]));
  dupFile.append('file', new Blob([new Uint8Array([2])]));
  const dupFileResp = await uploadRouter(
    new Request('http://localhost/upload', { body: dupFile, method: 'POST' }),
  );
  assert.equal(dupFileResp.status, 400);
  assert.deepEqual(await dupFileResp.json(), {
    code: 400,
    msg: 'duplicate multipart field file',
  });

  const dupMeta = new FormData();
  dupMeta.append('title', 'ok');
  dupMeta.append('file', new Blob([new Uint8Array([1])]));
  dupMeta.append('meta', '{"author":"a"}');
  dupMeta.append('meta', '{"author":"b"}');
  const dupMetaResp = await uploadRouter(
    new Request('http://localhost/upload', { body: dupMeta, method: 'POST' }),
  );
  assert.equal(dupMetaResp.status, 400);
  assert.deepEqual(await dupMetaResp.json(), {
    code: 400,
    msg: 'duplicate multipart field meta',
  });

  const missingFile = new FormData();
  missingFile.append('title', 'only-title');
  const missingResp = await uploadRouter(
    new Request('http://localhost/upload', {
      body: missingFile,
      method: 'POST',
    }),
  );
  assert.equal(missingResp.status, 400);
  const missingBody = (await missingResp.json()) as {
    code: number;
    msg: string;
  };
  assert.equal(missingBody.code, 400);
  assert.equal(typeof missingBody.msg, 'string');

  const badUtf8 = new FormData();
  badUtf8.append('title', new Blob([new Uint8Array([0xff, 0xfe])]));
  badUtf8.append('file', new Blob([new Uint8Array([1])]));
  const badUtf8Resp = await uploadRouter(
    new Request('http://localhost/upload', { body: badUtf8, method: 'POST' }),
  );
  assert.equal(badUtf8Resp.status, 400);
  assert.deepEqual(await badUtf8Resp.json(), {
    code: 400,
    msg: 'multipart field title is not valid UTF-8',
  });

  const badJson = new FormData();
  badJson.append('title', 'ok');
  badJson.append('file', new Blob([new Uint8Array([1])]));
  badJson.append('meta', '{broken');
  const badJsonResp = await uploadRouter(
    new Request('http://localhost/upload', { body: badJson, method: 'POST' }),
  );
  assert.equal(badJsonResp.status, 400);
  assert.deepEqual(await badJsonResp.json(), {
    code: 400,
    msg: 'invalid JSON in multipart field meta',
  });

  const malformed = await uploadRouter(
    new Request('http://localhost/upload', {
      body: 'not-a-valid-multipart-stream',
      headers: { 'Content-Type': 'multipart/form-data; boundary=missing' },
      method: 'POST',
    }),
  );
  assert.equal(malformed.status, 400);
  assert.deepEqual(await malformed.json(), {
    code: 400,
    msg: 'invalid multipart/form-data request body',
  });
});

test('createRouter supports custom multipart codec overrides', async () => {
  const customRouter = createRouter(
    [uploadAvatarOperation],
    {
      uploadAvatar(image) {
        return { bytes: Array.from(image) };
      },
    },
    {
      codecs: {
        'multipart/form-data': {
          async decode() {
            return { avatar: new Uint8Array([9, 8, 7]) };
          },
        },
      },
    },
  );
  const response = await customRouter(
    new Request('http://localhost/avatar', {
      body: 'custom',
      headers: { 'Content-Type': 'multipart/form-data; boundary=x' },
      method: 'POST',
    }),
  );
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { bytes: [9, 8, 7] });
});
