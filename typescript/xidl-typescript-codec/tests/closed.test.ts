import assert from 'node:assert/strict';
import test from 'node:test';
import { z } from 'zod';
import { deserialize, serialize, tryDeserialize, xjson } from '../src/index.js';

test('one owner checks renamed and promoted keys while nested objects stay strict', () => {
  const detail = z.strictObject({ id: xjson(z.number(), { name: 'itemId' }) });
  const fields = {
    base: xjson(detail, { flatten: true }),
    child: detail.nullish().transform(value => value ?? undefined),
    count: z.number(),
  };
  const closed = z.strictObject(fields);
  const sample = { child: { itemId: 2 }, count: 1, itemId: 3 };
  const model = { base: { id: 3 }, child: { id: 2 }, count: 1 };
  assert.deepEqual(closed.parse(deserialize(sample, closed)), model);
  assert.deepEqual(serialize(model, closed), sample);
  const empty = z.strictObject({});
  assert.equal(empty.safeParse(deserialize([], empty)).success, false);
  const typo = { ...sample, id: 4 };
  assert.deepEqual(deserialize(typo, z.object(fields)), model);
  assert.throws(() => deserialize(typo, closed), z.ZodError);
  const result = tryDeserialize(typo, closed);
  assert.equal(result.ok, false);
  assert.partialDeepStrictEqual(result.issues, [
    { code: 'unrecognized_keys', keys: ['id'] },
  ]);
  assert.equal(
    tryDeserialize({ ...sample, child: typo }, z.object(fields)).ok,
    false,
  );
});

test('a promoted collector sees only extras and cannot replace the selected tag', () => {
  const pattern = z.lazy(() => z.strictObject({ regex: z.string() }));
  const count = z.object({
    detail: xjson(
      z.object({
        extra: xjson(z.record(z.string(), z.number()), { flatten: true }),
      }),
      { flatten: true },
    ),
    max: z.number(),
  });
  const schema = z.discriminatedUnion('kind', [
    pattern.unwrap().extend({ kind: z.enum(['pattern', 'match']) }),
    count.extend({ kind: z.literal('count') }),
  ]);
  const input = { hits: 1, kind: 'count', max: 4 };
  const result = tryDeserialize(input, schema);
  assert.equal(result.ok, true);
  assert.deepEqual(result.value, {
    detail: { extra: { hits: 1 } },
    kind: 'count',
    max: 4,
  });
  assert.deepEqual(serialize(result.value, schema), input);
  assert.throws(
    () => serialize({ ...input, detail: { extra: { kind: 1 } } }, schema),
    /reserved discriminator/,
  );
  const typo = { kind: 'match', regex: '.', typo: 1 };
  const failure = tryDeserialize(typo, schema);
  assert.equal(failure.ok, false);
  assert.partialDeepStrictEqual(failure.issues, [
    { code: 'unrecognized_keys', keys: ['typo'] },
  ]);
  assert.equal(schema.safeParse(typo).success, false);
});
