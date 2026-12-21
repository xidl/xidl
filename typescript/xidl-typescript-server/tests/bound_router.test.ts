import assert from 'node:assert/strict';
import test from 'node:test';

import { createBoundRouter, defineOperation } from '../src/index.js';

type LookupService = Record<string, () => { id: number }>;

function lookupOperation(
  handler: string,
  path: string,
  options?: { method?: string; paths?: string[] },
) {
  return defineOperation<LookupService, string>({
    handler,
    method: options?.method ?? 'GET',
    path,
    paths: options?.paths,
    request: {
      args: [],
      body: { contentType: '', fields: [], kind: 'none' },
      cookies: [],
      headers: [],
      kind: 'none',
      path: [],
      query: [],
    },
    response: {
      bodyFields: [],
      bodyMode: 'return',
      contentType: 'application/json',
      cookies: [],
      headers: [],
      status: 200,
      stream: false,
    },
    security: [],
  });
}

test('createBoundRouter dispatches across services, aggregates methods, and forwards options', async () => {
  const first: LookupService = { first: () => ({ id: 1 }) };
  const second: LookupService = {
    remove: () => ({ id: 3 }),
    second: () => ({ id: 2 }),
  };
  let rejectedKind: string | undefined;
  const router = createBoundRouter(
    [
      { operation: lookupOperation('first', '/items/{id}'), service: first },
      {
        operation: lookupOperation('remove', '/items/{id}', {
          method: 'DELETE',
        }),
        service: second,
      },
      { operation: lookupOperation('second', '/second'), service: second },
    ],
    {
      onProtocolError(error) {
        rejectedKind = error.kind;
        return new Response(error.kind, {
          headers:
            error.kind === 'method_not_allowed'
              ? { Allow: error.allowedMethods.join(', ') }
              : undefined,
          status: error.status,
        });
      },
    },
  );

  const firstRes = await router(new Request('http://localhost/items/7'));
  assert.equal(firstRes.status, 200);
  assert.deepEqual(await firstRes.json(), { id: 1 });

  const deleteRes = await router(
    new Request('http://localhost/items/7', { method: 'DELETE' }),
  );
  assert.equal(deleteRes.status, 200);
  assert.deepEqual(await deleteRes.json(), { id: 3 });

  const secondRes = await router(new Request('http://localhost/second'));
  assert.equal(secondRes.status, 200);
  assert.deepEqual(await secondRes.json(), { id: 2 });

  const disallowed = await router(
    new Request('http://localhost/items/7', { method: 'PUT' }),
  );
  assert.equal(disallowed.status, 405);
  assert.equal(disallowed.headers.get('Allow'), 'DELETE, GET');
  assert.equal(rejectedKind, 'method_not_allowed');
});

test('createBoundRouter rejects conflicting routes while allowing distinct shapes', () => {
  const first: LookupService = { lookup: () => ({ id: 1 }) };
  const second: LookupService = { lookup: () => ({ id: 2 }) };

  assert.throws(
    () =>
      createBoundRouter(
        [
          {
            operation: lookupOperation('lookup', '/shared/{id}'),
            service: first,
          },
          {
            operation: lookupOperation('lookup', '/secondary/{slug}', {
              paths: ['/secondary/{slug}', '/shared/{slug}'],
            }),
            service: second,
          },
        ],
        {},
      ),
    {
      message: 'conflicting GET route /shared/{slug} across operation tables',
      name: 'Error',
    },
  );

  assert.throws(
    () =>
      createBoundRouter(
        [
          {
            operation: lookupOperation('lookupItem', '/items/{id}'),
            service: first,
          },
          {
            operation: lookupOperation('lookupSlug', '/items/{slug}'),
            service: first,
          },
        ],
        {},
      ),
    {
      message: 'conflicting GET route /items/{slug} within an operation table',
      name: 'Error',
    },
  );

  assert.doesNotThrow(() =>
    createBoundRouter(
      [
        {
          operation: lookupOperation('catchAll', '/files/{*rest}'),
          service: first,
        },
        {
          operation: lookupOperation('single', '/files/{id}'),
          service: second,
        },
      ],
      {},
    ),
  );

  assert.throws(
    () =>
      createBoundRouter(
        [
          {
            operation: lookupOperation('catchAll', '/files/{*rest}'),
            service: first,
          },
          {
            operation: lookupOperation('other', '/files/{*tail}'),
            service: second,
          },
        ],
        {},
      ),
    {
      message: 'conflicting GET route /files/{*tail} across operation tables',
      name: 'Error',
    },
  );
});
