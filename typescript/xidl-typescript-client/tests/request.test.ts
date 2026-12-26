import assert from 'node:assert/strict';
import test from 'node:test';
import { xjson } from 'xidl-typescript-codec';
import { z } from 'zod';

import {
  appendCookie,
  appendHeader,
  appendParam,
  applyClientAuth,
  encodeMultipartBody,
  encodeRequestBody,
} from '../src/index.js';

test('appendParam appends single and multi values', () => {
  const query = new URLSearchParams();
  appendParam(query, 'id', 7, false, false);
  appendParam(query, 'tag', ['a', 'b'], false, true);
  appendParam(query, 'opt', null, true, false);
  appendParam(query, 'missing', null, false, false);
  assert.equal(query.toString(), 'id=7&tag=a&tag=b&missing=');
});

test('appendParam encodes object values as json', () => {
  const query = new URLSearchParams();
  appendParam(query, 'filter', { x: 1 }, false, false);
  assert.equal(query.get('filter'), '{"x":1}');
});

test('appendHeader sets and appends multi values', () => {
  const headers = new Headers();
  appendHeader(headers, 'X-Rate', 3, false, false);
  appendHeader(headers, 'X-Tag', ['a', 'b'], false, true);
  appendHeader(headers, 'X-Opt', undefined, true, false);
  assert.equal(headers.get('X-Rate'), '3');
  assert.deepEqual(headers.getSetCookie && headers.get('X-Tag'), 'a, b');
  assert.equal(headers.get('X-Opt'), null);
});

test('appendCookie builds cookie pairs with uri encoding', () => {
  const cookies: string[] = [];
  appendCookie(cookies, 'session', 'a b', false, false);
  appendCookie(cookies, 'tag', ['x', 'y'], false, true);
  appendCookie(cookies, 'opt', null, true, false);
  assert.deepEqual(cookies, ['session=a%20b', 'tag=x', 'tag=y']);
});

test('applyClientAuth applies basic auth', () => {
  const headers = new Headers();
  applyClientAuth(
    '',
    new URLSearchParams(),
    headers,
    { kind: 'basic', password: 'p', username: 'u' },
    [{ kind: 'basic' }],
  );
  assert.match(headers.get('Authorization') ?? '', /^Basic /);
  assert.equal(atob((headers.get('Authorization') ?? '').slice(6)), 'u:p');
});

test('applyClientAuth applies bearer auth', () => {
  const headers = new Headers();
  applyClientAuth(
    '',
    new URLSearchParams(),
    headers,
    { kind: 'bearer', token: 'tok' },
    [{ kind: 'bearer' }],
  );
  assert.equal(headers.get('Authorization'), 'Bearer tok');
});

test('applyClientAuth applies api_key in header by default', () => {
  const headers = new Headers();
  applyClientAuth(
    '',
    new URLSearchParams(),
    headers,
    { kind: 'api_key', value: 'k' },
    [{ kind: 'api_key' }],
  );
  assert.equal(headers.get('x-api-key'), 'k');
});

test('applyClientAuth applies api_key in query', () => {
  const query = new URLSearchParams();
  applyClientAuth(
    '',
    query,
    new Headers(),
    { kind: 'api_key', location: 'query', name: 'key', value: 'k' },
    [{ kind: 'api_key', location: 'query', name: 'key' }],
  );
  assert.equal(query.get('key'), 'k');
});

test('applyClientAuth applies api_key in cookie', () => {
  const headers = new Headers();
  applyClientAuth(
    '',
    new URLSearchParams(),
    headers,
    { kind: 'api_key', location: 'cookie', name: 'sid', value: 'v' },
    [{ kind: 'api_key', location: 'cookie', name: 'sid' }],
  );
  assert.equal(headers.get('Cookie'), 'sid=v');
});

test('applyClientAuth throws when auth kind does not match requirements', () => {
  const headers = new Headers();
  assert.throws(
    () =>
      applyClientAuth(
        '/api/v1/whoami',
        new URLSearchParams(),
        headers,
        { kind: 'bearer', token: 'tok' },
        [{ kind: 'http_bearer' }],
      ),
    /does not satisfy security requirement/,
  );
  assert.equal(headers.get('Authorization'), null);
});

test('applyClientAuth ignores auth when operation has no requirements', () => {
  const headers = new Headers();
  applyClientAuth(
    '',
    new URLSearchParams(),
    headers,
    { kind: 'bearer', token: 'tok' },
    [],
  );
  assert.equal(headers.get('Authorization'), null);
});

test('encodeRequestBody encodes json with schema', () => {
  const body = encodeRequestBody({ name: 'x' }, 'application/json', {});
  assert.equal(body, '{"name":"x"}');
});

test('encodeRequestBody encodes form data', () => {
  const body = encodeRequestBody(
    { a: '1', b: ['2', '3'] },
    'application/x-www-form-urlencoded',
    {},
  );
  assert.ok(body instanceof URLSearchParams);
  assert.equal((body as URLSearchParams).toString(), 'a=1&b=2&b=3');
});

test('encodeRequestBody uses custom codec', () => {
  const body = encodeRequestBody('raw', 'application/cbor', {
    'application/cbor': {
      encode: value => new TextEncoder().encode(String(value)),
    },
  });
  assert.ok(body instanceof Uint8Array);
});

test('encodeRequestBody returns binary payload directly for application/octet-stream', () => {
  const raw = new Uint8Array([0, 1, 255]);
  const body = encodeRequestBody(raw, 'application/octet-stream', {});
  assert.equal(body, raw);
});

test('encodeRequestBody throws for unsupported content type', () => {
  assert.throws(
    () => encodeRequestBody({}, 'application/unknown', {}),
    /unsupported request content type/,
  );
});

test('encodeMultipartBody encodes binary, list, text, and json parts', async () => {
  const subarray = new Uint8Array([99, 7, 8, 99]).subarray(1, 3);
  const requestSchema = z.object({
    meta: z.object({
      author: xjson(z.string(), { name: 'wire_author' }),
    }),
  });
  const body = encodeMultipartBody(
    {
      absent: undefined,
      content: subarray,
      emptyFiles: [],
      emptyTags: [],
      files: [new Uint8Array([10]), [20, 30]],
      meta: { author: 'alice' },
      nullOpt: null,
      tags: ['a', 'b'],
      title: 'report',
    },
    [
      { key: 'title', partKind: 'text', wireName: 'title' },
      { key: 'absent', optional: true, partKind: 'text', wireName: 'absent' },
      {
        key: 'nullOpt',
        optional: true,
        partKind: 'text',
        wireName: 'null_opt',
      },
      { key: 'tags', partKind: 'text_list', wireName: 'tags' },
      { key: 'emptyTags', partKind: 'text_list', wireName: 'empty_tags' },
      { key: 'content', partKind: 'binary', wireName: 'file' },
      { key: 'files', partKind: 'binary_list', wireName: 'files' },
      { key: 'emptyFiles', partKind: 'binary_list', wireName: 'empty_files' },
      { key: 'meta', partKind: 'json', wireName: 'meta' },
    ],
    {},
    requestSchema,
  );
  assert.ok(body instanceof FormData);
  assert.equal(body.get('title'), 'report');
  assert.equal(body.get('absent'), null);
  assert.equal(body.get('null_opt'), null);
  assert.deepEqual(body.getAll('tags'), ['a', 'b']);
  assert.deepEqual(body.getAll('empty_tags'), []);
  assert.deepEqual(body.getAll('empty_files'), []);

  const file = body.get('file');
  assert.ok(file instanceof File);
  assert.equal(file.name, 'file');
  assert.equal(file.type, 'application/octet-stream');
  assert.deepEqual(
    new Uint8Array(await file.arrayBuffer()),
    new Uint8Array([7, 8]),
  );

  const files = body.getAll('files');
  assert.equal(files.length, 2);
  assert.deepEqual(
    new Uint8Array(await (files[0] as Blob).arrayBuffer()),
    new Uint8Array([10]),
  );
  assert.deepEqual(
    new Uint8Array(await (files[1] as Blob).arrayBuffer()),
    new Uint8Array([20, 30]),
  );

  const meta = body.get('meta');
  assert.ok(meta instanceof Blob);
  assert.equal(meta.type, 'application/json');
  assert.equal(await meta.text(), '{"wire_author":"alice"}');
});

test('encodeMultipartBody delegates to custom multipart codec', () => {
  const custom = encodeMultipartBody(
    { title: 'x' },
    [{ key: 'title', partKind: 'text', wireName: 'title' }],
    {
      'multipart/form-data': {
        encode: value => JSON.stringify(value),
      },
    },
  );
  assert.equal(custom, '{"title":"x"}');
});
