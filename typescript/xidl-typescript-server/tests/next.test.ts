import assert from 'node:assert/strict';
import test from 'node:test';

import { z } from 'zod';

import { defineOperation, XidlServerError } from '../src/index.js';
import { createNextRoute } from '../src/next.js';

interface UserServer {
  createUser(id: number, name: string): Promise<{ id: number; name: string }>;
  getUser(id: number): Promise<{ id: number; name: string }>;
}

const userSchema = z.object({ id: z.number(), name: z.string() });
const getUser = defineOperation<UserServer, 'getUser'>({
  handler: 'getUser',
  method: 'GET',
  path: '/users/{id}',
  request: {
    args: ['id'],
    body: { contentType: '', fields: [], kind: 'none' },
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
    schema: z.object({ id: z.coerce.number() }),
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

const createUser = defineOperation<UserServer, 'createUser'>({
  handler: 'createUser',
  method: 'POST',
  path: '/users',
  request: {
    args: ['id', 'name'],
    body: {
      contentType: 'application/json',
      fields: [
        { key: 'id', wireName: 'id' },
        { key: 'name', wireName: 'name' },
      ],
      kind: 'value',
      schema: userSchema,
    },
    cookies: [],
    headers: [],
    kind: 'object',
    path: [],
    query: [],
    schema: userSchema,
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

test('createNextRoute decodes Next.js params and returns JSON', async () => {
  const server: UserServer = {
    async createUser(id, name) {
      return { id, name };
    },
    async getUser(id) {
      return { id, name: 'Alice' };
    },
  };
  const handler = createNextRoute(getUser, server);
  const response = await handler(new Request('http://localhost/users/7'), {
    params: Promise.resolve({ id: '7' }),
  });

  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { id: 7, name: 'Alice' });
});

test('createNextRoute decodes JSON request bodies', async () => {
  const server: UserServer = {
    async createUser(id, name) {
      return { id, name };
    },
    async getUser() {
      throw new XidlServerError(404, 'not found');
    },
  };
  const handler = createNextRoute(createUser, server);
  const response = await handler(
    new Request('http://localhost/users', {
      body: JSON.stringify({ id: 3, name: 'Bob' }),
      headers: { 'Content-Type': 'application/json' },
      method: 'POST',
    }),
    { params: Promise.resolve({}) },
  );

  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { id: 3, name: 'Bob' });
});

test('createNextRoute preserves numeric-looking string params', async () => {
  interface StringIdServer {
    getItem(id: string): { id: string };
  }
  const operation = defineOperation<StringIdServer, 'getItem'>({
    ...getUser,
    handler: 'getItem',
    request: {
      ...getUser.request,
      schema: z.object({ id: z.coerce.string() }),
    },
  });
  const handler = createNextRoute(operation, {
    getItem: id => ({ id }),
  });

  const response = await handler(new Request('http://localhost/items/001'), {
    params: Promise.resolve({ id: '001' }),
  });

  assert.deepEqual(await response.json(), { id: '001' });
});

test('createNextRoute maps body wire names to service keys', async () => {
  interface AliasServer {
    createItem(displayName: string): { displayName: string };
  }
  const schema = z.object({ displayName: z.string() });
  const operation = defineOperation<AliasServer, 'createItem'>({
    handler: 'createItem',
    method: 'POST',
    path: '/items',
    request: {
      args: ['displayName'],
      body: {
        contentType: 'application/json',
        fields: [{ key: 'displayName', wireName: 'display_name' }],
        kind: 'value',
        schema,
      },
      cookies: [],
      headers: [],
      kind: 'object',
      path: [],
      query: [],
      schema,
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
  const handler = createNextRoute(operation, {
    createItem: displayName => ({ displayName }),
  });

  const response = await handler(
    new Request('http://localhost/items', {
      body: JSON.stringify({ display_name: 'Alice' }),
      headers: { 'Content-Type': 'application/json' },
      method: 'POST',
    }),
    { params: Promise.resolve({}) },
  );

  assert.deepEqual(await response.json(), { displayName: 'Alice' });
});

test('createNextRoute passes the response schema to custom codecs', async () => {
  let receivedSchema: unknown;
  const operation = defineOperation<UserServer, 'createUser'>({
    ...createUser,
    response: { ...createUser.response, schema: userSchema },
  });
  const handler = createNextRoute(
    operation,
    {
      createUser: async (id, name) => ({ id, name }),
      getUser: async id => ({ id, name: 'Alice' }),
    },
    {
      codecs: {
        'application/json': {
          encode(value, schema) {
            receivedSchema = schema;
            return JSON.stringify(value);
          },
        },
      },
    },
  );

  await handler(
    new Request('http://localhost/users', {
      body: JSON.stringify({ id: 3, name: 'Bob' }),
      headers: { 'Content-Type': 'application/json' },
      method: 'POST',
    }),
    { params: Promise.resolve({}) },
  );

  assert.equal(receivedSchema, userSchema);
});

test('createNextRoute maps declared server errors', async () => {
  const notFound = new XidlServerError(404, 'not found');
  const server: UserServer = {
    async createUser(id, name) {
      return { id, name };
    },
    async getUser() {
      throw notFound;
    },
  };
  const handler = createNextRoute(
    {
      ...getUser,
      errors: {
        match: error =>
          error === notFound
            ? { body: { code: 404, msg: 'not found' }, status: 404 }
            : undefined,
      },
    },
    server,
  );
  const response = await handler(new Request('http://localhost/users/9'), {
    params: Promise.resolve({ id: '9' }),
  });

  assert.equal(response.status, 404);
  assert.deepEqual(await response.json(), {
    code: 404,
    msg: 'not found',
  });
});

test('createNextRoute rejects with the original unexpected error', async () => {
  const failure = new Error('backend failure');
  const server: UserServer = {
    async createUser(id, name) {
      return { id, name };
    },
    async getUser() {
      throw failure;
    },
  };
  const handler = createNextRoute(getUser, server);
  await assert.rejects(
    handler(new Request('http://localhost/users/9'), {
      params: Promise.resolve({ id: '9' }),
    }),
    error => error === failure,
  );
});

test('Next.js application code can map an undeclared XidlServerError', async () => {
  const teapot = new XidlServerError(418, 'teapot');
  const server: UserServer = {
    async createUser(id, name) {
      return { id, name };
    },
    async getUser() {
      throw teapot;
    },
  };
  const handler = createNextRoute(getUser, server);
  const request = new Request('http://localhost/users/9');
  const context = { params: Promise.resolve({ id: '9' }) };
  await assert.rejects(handler(request, context), error => error === teapot);
  const response = await handler(request, context).catch(error => {
    if (error instanceof XidlServerError) {
      return Response.json(
        { code: error.code, msg: error.msg },
        { status: error.code },
      );
    }
    throw error;
  });

  assert.equal(response.status, 418);
  assert.deepEqual(await response.json(), {
    code: 418,
    msg: 'teapot',
  });
});

test('Next params remain decoded and rejected parameter promises propagate', async () => {
  const operation = defineOperation<{ read(id: string): string }, 'read'>({
    ...getUser,
    handler: 'read',
    request: { ...getUser.request, schema: z.object({ id: z.string() }) },
    response: {
      ...getUser.response,
      contentType: 'text/plain',
      fixedHeaders: { 'X-Version': 'v2' },
    },
  });
  const handler = createNextRoute(operation, { read: id => id });
  for (const id of ['%2F', '%', 'a/b']) {
    const response = await handler(
      new Request('http://localhost/users/ignored'),
      {
        params: Promise.resolve({ id }),
      },
    );
    assert.equal(response.status, 200);
    assert.equal(await response.text(), id);
    assert.equal(response.headers.get('X-Version'), 'v2');
  }
  const failure = new XidlServerError(400, 'invalid route');
  await assert.rejects(
    handler(new Request('http://localhost/users/ignored'), {
      params: Promise.reject(failure),
    }),
    error => error === failure,
  );
});

test('Next.js forwards validation details and applies fixed headers to a replacement', async () => {
  const handler = createNextRoute(
    {
      ...getUser,
      response: { ...getUser.response, fixedHeaders: { 'X-Version': 'v2' } },
    },
    { createUser: () => assert.fail(), getUser: () => assert.fail() },
    {
      onProtocolError(error) {
        assert.equal(error.kind, 'bad_request');
        assert.equal(error.status, 400);
        assert.equal(error.message, 'invalid request');
        assert(Array.isArray(error.detail) && error.detail.length > 0);
        return new Response('invalid id', { status: 422 });
      },
    },
  );
  const response = await handler(new Request('http://test/users/invalid'), {
    params: Promise.resolve({ id: 'invalid' }),
  });
  assert.equal(response.status, 422);
  assert.equal(response.headers.get('X-Version'), 'v2');
  assert.equal(await response.text(), 'invalid id');
});
