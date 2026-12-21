import assert from 'node:assert/strict';
import test from 'node:test';
import { z } from 'zod';

import {
  createRouter,
  defineOperation,
  type ProtocolError,
} from '../src/index.js';

class BadRequest extends Error {}
class NotFound extends Error {}

interface Items {
  save(name: string): void;
}

const save = defineOperation<Items, 'save'>({
  errors: {
    match(error) {
      if (error instanceof BadRequest) {
        return { body: { reason: 'bad item' }, status: 400 };
      }
      if (error instanceof NotFound) {
        return { body: { reason: 'missing item' }, status: 404 };
      }
    },
  },
  handler: 'save',
  method: 'POST',
  path: '/items',
  request: {
    args: ['name'],
    body: {
      contentType: 'application/json',
      fields: [{ key: 'name', wireName: 'name' }],
      kind: 'value',
    },
    cookies: [],
    headers: [],
    kind: 'object',
    path: [],
    query: [],
    schema: z.object({ name: z.string() }),
  },
  response: {
    bodyFields: [],
    bodyMode: 'none',
    contentType: 'application/json',
    cookies: [],
    headers: [],
    status: 204,
    stream: false,
  },
  security: [],
});

const url = 'http://test/items';
const post = (body: string, headers: Record<string, string> = {}) =>
  new Request(url, {
    body,
    headers: { 'Content-Type': 'application/json', ...headers },
    method: 'POST',
  });
const unexpected = () => assert.fail('unexpected protocol rejection');

test('only protocol rejections reach the hook with the original request and routing facts', async () => {
  const cases: {
    hasDetail?: boolean;
    kind: ProtocolError['kind'];
    request: Request;
    status: ProtocolError['status'];
  }[] = [
    { kind: 'bad_request', request: post('{'), status: 400 },
    { hasDetail: true, kind: 'bad_request', request: post('{}'), status: 400 },
    {
      kind: 'not_found',
      request: new Request('http://test/missing'),
      status: 404,
    },
    {
      kind: 'method_not_allowed',
      request: new Request(url, { method: 'DELETE' }),
      status: 405,
    },
    {
      kind: 'not_acceptable',
      request: post('{}', { Accept: 'text/plain' }),
      status: 406,
    },
    {
      kind: 'unsupported_media_type',
      request: post('text', { 'Content-Type': 'text/plain' }),
      status: 415,
    },
  ];
  const routes = [{ ...save, method: 'PUT' }, save];
  const items = { save: () => assert.fail('unexpected dispatch') };
  const fallback = createRouter(routes, items);
  for (const { hasDetail, kind, request, status } of cases) {
    const original = await fallback(request.clone());
    const payload = await original.json();
    assert.equal(original.status, status);
    assert.equal(payload.code, status);
    assert.equal(typeof payload.msg, 'string');
    assert.ok(payload.msg.length > 0);
    if (kind === 'method_not_allowed') {
      assert.equal(original.headers.get('Allow'), 'POST, PUT');
    }
    const replacement = new Response('custom', { status: 422 });
    const serve = createRouter(routes, items, {
      async onProtocolError(error, received) {
        assert.equal(received, request);
        assert.equal(error.kind, kind);
        assert.equal(error.status, status);
        assert.equal(error.message, payload.msg);
        if (kind === 'method_not_allowed') {
          assert.deepEqual(error.allowedMethods, ['POST', 'PUT']);
        }
        if (hasDetail) {
          assert.ok(
            error.kind === 'bad_request' &&
              Array.isArray(error.detail) &&
              error.detail.length > 0,
          );
          assert.deepEqual(error.detail, payload.detail);
        } else if (error.kind === 'bad_request') {
          assert.equal(error.detail, undefined);
        }
        return replacement;
      },
    });
    assert.equal(await serve(request), replacement);
  }
});

test('operation fixedHeaders still apply when onProtocolError replaces a rejection', async () => {
  const versionedSave = {
    ...save,
    response: {
      ...save.response,
      fixedHeaders: { 'X-API-Version': '2025-01-01' },
    },
  };
  const serve = createRouter(
    [versionedSave],
    { save: () => assert.fail('unexpected dispatch') },
    { onProtocolError: () => new Response('custom', { status: 422 }) },
  );
  const response = await serve(post('{'));
  assert.equal(response.status, 422);
  assert.equal(response.headers.get('X-API-Version'), '2025-01-01');
  assert.equal(await response.text(), 'custom');
});

test('declared BadRequest and NotFound responses bypass protocol replacement', async () => {
  const serve = createRouter(
    [save],
    {
      save(name) {
        throw name === 'bad' ? new BadRequest() : new NotFound();
      },
    },
    { onProtocolError: unexpected },
  );
  for (const [name, status] of [
    ['bad', 400],
    ['missing', 404],
  ] as const) {
    const response = await serve(post(JSON.stringify({ name })));
    assert.equal(response.status, status);
    assert.deepEqual(await response.json(), { reason: `${name} item` });
  }
});

test('service, authorization, codec and protocol hook errors retain their identity', async () => {
  const failure = new SyntaxError('outside the protocol');
  const fail = (): never => {
    throw failure;
  };
  const items = { save: fail };
  const options = { onProtocolError: unexpected };
  for (const serve of [
    createRouter([save], items, options),
    createRouter([save], { save: unexpected }, { ...options, authorize: fail }),
    createRouter(
      [save],
      { save: unexpected },
      { ...options, codecs: { 'application/json': { decode: fail } } },
    ),
  ]) {
    await assert.rejects(
      serve(post('{"name":"item"}')),
      error => error === failure,
    );
  }
  const serve = createRouter([save], items, {
    onProtocolError: async () => fail(),
  });
  for (const rejected of [post('{'), new Request('http://test/missing')]) {
    await assert.rejects(serve(rejected), error => error === failure);
  }
});
