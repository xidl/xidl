import assert from 'node:assert/strict';
import { XidlClientError } from 'xidl-typescript-client';
import { ResponseValidationError } from 'xidl-typescript-server';
import { z } from 'zod';
import { ItemsClient } from './numeric_bounds.client.js';
import { RateLimited } from './numeric_bounds.errors.js';
import {
  ItemsListRequestSchema,
  ItemsUpdateRequestSchema,
  ItemsUpdateResponseSchema,
} from './numeric_bounds.iface.zod.js';
import { ItemsOperations } from './numeric_bounds.server.js';
import {
  BudgetConfigSchema,
  CountSchema,
  PayloadSchema,
  RateLimitedSchema,
  RatioSchema,
} from './numeric_bounds.zod.js';

const i64Min = -(2 ** 63);
const i64MinNext = -(2 ** 63) + 1024;
const u64MaxF64 = 2 ** 64 - 2048;
const u64Overflow = 2 ** 64;

const validBudget = {
  alias_count: 50,
  alias_ratio: 0.25,
  bounded_i64: 9007199254740991,
  bounded_u64: u64MaxF64,
  capped: 0,
  daily_budget: 100000,
  limit: 5,
  optional_count: 1,
  ratio: 1,
};

assert.deepEqual(BudgetConfigSchema.parse(validBudget), validBudget);
assert.equal(
  BudgetConfigSchema.parse({
    ...validBudget,
    bounded_i64: i64MinNext,
    daily_budget: 0,
    limit: 500,
    optional_count: null,
    ratio: 0,
  }).optional_count,
  undefined,
);

// Struct member bounds and single-sided primitive preservation.
for (const patch of [
  { daily_budget: -1 },
  { daily_budget: 100001 },
  { daily_budget: 10.5 },
  { limit: 4 },
  { limit: 501 },
  { capped: -1 },
  { capped: 101 },
  { ratio: -0.01 },
  { ratio: 1.01 },
  { ratio: Number.NaN },
  { ratio: Number.POSITIVE_INFINITY },
  { alias_count: 0 },
  { alias_count: 101 },
  { alias_count: 1.5 },
  { optional_count: 0 },
  { alias_ratio: 0.51 },
  { bounded_i64: i64Min },
  { bounded_i64: 9007199254740992 },
  { bounded_u64: -1 },
  { bounded_u64: u64Overflow },
]) {
  assert.equal(
    BudgetConfigSchema.safeParse({ ...validBudget, ...patch }).success,
    false,
    JSON.stringify(patch),
  );
}

// Narrowing typedef aliases must not mutate the base typedef schemas.
assert.equal(CountSchema.safeParse(0).success, true);
assert.equal(CountSchema.safeParse(4294967295).success, true);
assert.equal(CountSchema.safeParse(-1).success, false);
assert.equal(RatioSchema.safeParse(10).success, true);

// Union arm numeric bounds.
assert.equal(PayloadSchema.safeParse({ data: 10, tag: '0' }).success, true);
assert.equal(PayloadSchema.safeParse({ data: 0, tag: '0' }).success, false);
assert.equal(PayloadSchema.safeParse({ data: 11, tag: '0' }).success, false);
assert.equal(PayloadSchema.safeParse({ data: 0.5, tag: '1' }).success, true);
assert.equal(PayloadSchema.safeParse({ data: 1.5, tag: '1' }).success, false);
assert.equal(PayloadSchema.safeParse({ data: 20, tag: '2' }).success, true);
assert.equal(PayloadSchema.safeParse({ data: -1, tag: '2' }).success, false);
assert.equal(PayloadSchema.safeParse({ data: 21, tag: '2' }).success, false);

// Exception model schema and REST server error matching.
assert.equal(
  RateLimitedSchema.safeParse({ bucket: 10, code: 100, retry_after: 3600 })
    .success,
  true,
);
assert.equal(
  RateLimitedSchema.safeParse({ bucket: 11, code: 100, retry_after: 3600 })
    .success,
  false,
);
assert.equal(
  RateLimitedSchema.safeParse({ bucket: 5, code: 99, retry_after: 3600 })
    .success,
  false,
);
assert.equal(
  RateLimitedSchema.safeParse({ bucket: 5, code: 100, retry_after: 0 }).success,
  false,
);

const matched = ItemsOperations.list.errors?.match(
  new RateLimited({ bucket: 5, code: 100, retry_after: 60 }),
);
assert.equal(matched?.status, 429);
assert.deepEqual(matched?.body, { code: 100 });
assert.equal(matched?.headers.get('Retry-After'), '60');
for (const [invalidError, expectedField] of [
  [new RateLimited({ bucket: 5, code: 100, retry_after: 0 }), 'retry_after'],
  [new RateLimited({ bucket: 5, code: 100, retry_after: 3601 }), 'retry_after'],
  [new RateLimited({ bucket: 11, code: 100, retry_after: 60 }), 'bucket'],
  [new RateLimited({ bucket: 5, code: 99, retry_after: 60 }), 'code'],
] as const) {
  assert.throws(
    () => ItemsOperations.list.errors?.match(invalidError),
    err => {
      assert.ok(err instanceof ResponseValidationError);
      assert.ok(
        err.issues.some(
          issue => (issue as { path?: unknown[] }).path?.[0] === expectedField,
        ),
      );
      return true;
    },
  );
}

// Operation request coercion (path, query, header, cookie) and strict schemas.
const validList = {
  header_limit: '50',
  id: '1',
  offset: '-10',
  page_size: '100',
  ratio: '0.5',
  tier: '5',
};
assert.deepEqual(ItemsListRequestSchema.parse(validList), {
  header_limit: 50,
  id: 1,
  offset: -10,
  page_size: 100,
  ratio: 0.5,
  tier: 5,
});
assert.equal(
  ItemsListRequestSchema.parse({ ...validList, tier: undefined }).tier,
  undefined,
);
for (const patch of [
  { id: '0' },
  { id: '4294967296' },
  { page_size: '0' },
  { page_size: '101' },
  { page_size: 101 },
  { offset: '-11' },
  { offset: '11' },
  { ratio: '-0.1' },
  { ratio: '1.1' },
  { header_limit: '-1' },
  { header_limit: '51' },
  { tier: '-1' },
  { tier: '6' },
]) {
  assert.equal(
    ItemsListRequestSchema.safeParse({ ...validList, ...patch }).success,
    false,
    JSON.stringify(patch),
  );
}

assert.equal(
  ItemsUpdateRequestSchema.safeParse({ count: 500, weight: 1 }).success,
  true,
);
assert.equal(
  ItemsUpdateRequestSchema.safeParse({ count: 0, weight: 1 }).success,
  false,
);
assert.equal(
  ItemsUpdateRequestSchema.safeParse({ count: 501, weight: 1 }).success,
  false,
);
assert.equal(
  ItemsUpdateRequestSchema.safeParse({ count: 10, weight: 1.5 }).success,
  false,
);
assert.equal(
  ItemsUpdateResponseSchema.safeParse({ applied: 10 }).success,
  true,
);
assert.equal(
  ItemsUpdateResponseSchema.safeParse({ applied: 0 }).success,
  false,
);
assert.equal(
  ItemsUpdateResponseSchema.safeParse({ applied: 11 }).success,
  false,
);

// Client validates request params, 200 responses, and 429 exception bounds.
let fetchCalls = 0;
let nextResponse = (): Response => {
  const body = JSON.stringify(validBudget);
  return new Response(body, {
    headers: { 'Content-Type': 'application/json' },
    status: 200,
  });
};
const client = new ItemsClient('http://example.invalid', {
  fetch: async () => {
    fetchCalls += 1;
    return nextResponse();
  },
});

await assert.rejects(
  () => client.list(1, 101, 0, 0.5, 10),
  err => {
    assert.ok(err instanceof z.ZodError);
    assert.deepEqual(err.issues[0]?.path, ['page_size']);
    return true;
  },
);
assert.equal(fetchCalls, 0);

const okBudget = await client.list(1, 100, -10, 0.5, 10, 5);
assert.deepEqual(okBudget, validBudget);
assert.equal(fetchCalls, 1);

nextResponse = () => {
  const body = JSON.stringify({ ...validBudget, daily_budget: 200000 });
  return new Response(body, {
    headers: { 'Content-Type': 'application/json' },
    status: 200,
  });
};
await assert.rejects(
  () => client.list(1, 100, 0, 0.5, 10),
  err => {
    assert.ok(err instanceof z.ZodError);
    assert.deepEqual(err.issues[0]?.path, ['daily_budget']);
    return true;
  },
);

nextResponse = () => {
  const headers = new Headers({
    'Content-Type': 'application/json',
    'Retry-After': '60',
    'Set-Cookie': 'x_bucket=5',
  });
  return new Response(JSON.stringify({ code: 100 }), { headers, status: 429 });
};
await assert.rejects(
  () => client.list(1, 100, 0, 0.5, 10),
  err => {
    assert.ok(err instanceof RateLimited);
    assert.equal(err.retry_after, 60);
    assert.equal(err.bucket, 5);
    assert.equal(err.code, 100);
    return true;
  },
);

nextResponse = () => {
  const headers = new Headers({
    'Content-Type': 'application/json',
    'Retry-After': '60',
    'Set-Cookie': 'x_bucket=5',
  });
  return new Response(JSON.stringify({ code: 99 }), { headers, status: 429 });
};
await assert.rejects(
  () => client.list(1, 100, 0, 0.5, 10),
  err => err instanceof XidlClientError && err.status === 429,
);

nextResponse = () => {
  const headers = new Headers({
    'Content-Type': 'application/json',
    'Retry-After': '0',
    'Set-Cookie': 'x_bucket=5',
  });
  return new Response(JSON.stringify({ code: 100 }), { headers, status: 429 });
};
await assert.rejects(
  () => client.list(1, 100, 0, 0.5, 10),
  err => err instanceof z.ZodError,
);

console.log('PASS: numeric bounds');
