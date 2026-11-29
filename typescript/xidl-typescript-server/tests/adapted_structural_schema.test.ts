import assert from 'node:assert/strict';
import test from 'node:test';
import { z } from 'zod';

import { createAdaptedRouter, defineOperation } from '../src/index.js';

const responseSpec = {
  bodyFields: [{ key: 'return', wireName: 'return' }],
  bodyMode: 'return' as const,
  contentType: 'application/json',
  cookies: [],
  headers: [],
  status: 200,
  stream: false,
};

test('adapted routers detect object schemas structurally across Zod copies', async () => {
  interface UpdateService {
    update(
      id: number,
      body: Record<string, unknown>,
    ): {
      id: number;
      ok: boolean;
    };
  }

  const bodySchema = z.object({
    full_name: z.string(),
  });
  const requestObject = z.object({
    body: bodySchema,
    id: z.coerce.number().int(),
  });
  const structuralSchema = {
    _zod: { def: { type: 'object' } },
    parse: (value: unknown) => requestObject.parse(value),
    safeParse: (value: unknown) => requestObject.safeParse(value),
    shape: requestObject.shape,
  } as unknown as typeof requestObject;

  const operations = {
    update: defineOperation<UpdateService, 'update'>({
      handler: 'update',
      method: 'POST',
      path: '/items/{id}',
      request: {
        args: ['id', 'body'],
        body: {
          contentType: 'application/json',
          fields: [{ key: 'body', wireName: 'body' }],
          kind: 'value',
          schema: bodySchema,
          singleKey: 'body',
        },
        cookies: [],
        headers: [],
        kind: 'object',
        path: [
          {
            catchAll: false,
            key: 'id',
            multi: false,
            parameter: 'id',
            wireName: 'id',
          },
        ],
        query: [],
        schema: structuralSchema,
      },
      response: responseSpec,
      security: [],
    }),
  } as const;

  let seenId: unknown;
  let seenBody: Record<string, unknown> | undefined;
  const router = createAdaptedRouter('v1', operations, {
    update: {
      dispatch: (_version, raw) => {
        seenId = raw.id;
        seenBody = raw.body as Record<string, unknown>;
        return {
          dispatched: true,
          projected: true,
          value: { ok: true, value: { id: raw.id, ok: true } },
        };
      },
    },
  });

  const response = await router(
    new Request('http://localhost/items/42', {
      body: JSON.stringify({ full_name: 'Ada', future_field: 'v2-only' }),
      headers: { 'Content-Type': 'application/json' },
      method: 'POST',
    }),
  );

  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { id: 42, ok: true });
  assert.equal(seenId, 42);
  assert.deepEqual(seenBody, {
    full_name: 'Ada',
    future_field: 'v2-only',
  });
});
