import assert from 'node:assert/strict';
import test from 'node:test';
import { z } from 'zod';

import {
  type AdapterOperationBinding,
  createAdaptedRouter,
  createRouter,
  createVersionedAdapterRouter,
  defineOperation,
  type ProtocolError,
  VersionProjectionError,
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
  const cases: [Request, ProtocolError['kind']][] = [
    [post('{'), 'bad_request'],
    [new Request('http://test/missing'), 'not_found'],
    [new Request(url, { method: 'DELETE' }), 'method_not_allowed'],
    [post('{}', { Accept: 'text/plain' }), 'not_acceptable'],
    [post('text', { 'Content-Type': 'text/plain' }), 'unsupported_media_type'],
  ];
  const routes = [{ ...save, method: 'PUT' }, save];
  const items = { save: () => assert.fail('unexpected dispatch') };
  const fallback = createRouter(routes, items);
  for (const [request, kind] of cases) {
    const original = await fallback(request.clone());
    const { code, msg } = await original.json();
    assert.equal(original.status, code);
    if (kind === 'method_not_allowed') {
      assert.equal(original.headers.get('Allow'), 'POST, PUT');
    }
    const replacement = new Response('custom', { status: 422 });
    const serve = createRouter(routes, items, {
      async onProtocolError(error, received) {
        assert.equal(received, request);
        assert.deepEqual(error, {
          kind,
          message: msg,
          status: code,
          ...(kind === 'method_not_allowed'
            ? { allowedMethods: ['POST', 'PUT'] }
            : {}),
        });
        return replacement;
      },
    });
    assert.equal(await serve(request), replacement);
  }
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

test('adapter validation, projection and version resolution stay separate', async () => {
  const issues = [{ message: 'invalid item', path: ['name'] }];
  const binding: AdapterOperationBinding<'v1'> = {
    dispatch(version, raw) {
      return {
        dispatched: false,
        error:
          raw.name === 'old'
            ? {
                direction: 'upcast',
                reason: 'cannot project',
                typePath: 'Item',
                version,
              }
            : { issues, kind: 'Validation', operation: 'Items.save', version },
      };
    },
  };
  const routerOptions = {
    onProtocolError(error: ProtocolError) {
      return Response.json(error, { headers: { Vary: 'Origin' }, status: 422 });
    },
  };
  const single = createAdaptedRouter(
    'v1',
    { save },
    { save: binding },
    routerOptions,
  );
  const versioned = createVersionedAdapterRouter({
    onVersionError: error => new Response(error.kind, { status: error.status }),
    parameter: { in: 'header', name: 'X-Version' },
    routerOptions,
    versions: [
      {
        id: 'v1',
        interfaces: [
          { operations: [{ binding, operation: save }], version: 'v1' },
        ],
        value: '2026-01-01',
      },
    ],
  });
  const version = { 'X-Version': '2026-01-01' };
  for (const serve of [single, versioned]) {
    const response = await serve(post('{"name":"bad"}', version));
    assert.equal(response.status, 422);
    assert.equal(
      response.headers.get('Vary'),
      serve === single ? 'Origin' : 'Origin, X-Version',
    );
    assert.deepEqual(await response.json(), {
      detail: issues,
      kind: 'bad_request',
      message: 'request validation failed',
      status: 400,
    });
    await assert.rejects(
      serve(post('{"name":"old"}', version)),
      VersionProjectionError,
    );
  }
  const missing = await versioned(post('{}'));
  assert.equal(missing.status, 400);
  assert.equal(await missing.text(), 'missing');
  assert.equal(missing.headers.get('Vary'), 'X-Version');
});
