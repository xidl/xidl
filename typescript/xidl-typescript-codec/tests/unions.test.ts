import assert from 'node:assert/strict';
import test from 'node:test';
import { z } from 'zod';
import { deserialize, serialize, tryDeserialize, xjson } from '../src/index.js';

test('union branches retain nested wire metadata in objects and collections', () => {
  const item = z.object({
    note: xjson(z.string().optional(), { ignore: true }),
    sku: xjson(z.string(), { name: 'sku_id' }),
  });
  const schema = z.union([
    z.object({ data: item, tag: z.enum(['0', '1']) }),
    z.object({ data: z.array(item), tag: z.literal('2') }),
    z.object({ data: z.string(), tag: z.literal('default') }),
  ]);
  for (const [model, wire] of [
    [
      { data: { sku: '雪' }, tag: '0' },
      { data: { sku_id: '雪' }, tag: '0' },
    ],
    [
      { data: { sku: '雪' }, tag: '1' },
      { data: { sku_id: '雪' }, tag: '1' },
    ],
    [
      { data: [{ sku: '雪' }], tag: '2' },
      { data: [{ sku_id: '雪' }], tag: '2' },
    ],
    [
      { data: [], tag: '2' },
      { data: [], tag: '2' },
    ],
    [
      { data: 'retired', tag: 'default' },
      { data: 'retired', tag: 'default' },
    ],
  ]) {
    assert.deepEqual(serialize(schema.parse(model), schema), wire);
    assert.deepEqual(schema.parse(deserialize(wire, schema)), model);
  }
  assert.deepEqual(
    serialize({ data: { note: 'private', sku: '雪' }, tag: '1' }, schema),
    { data: { sku_id: '雪' }, tag: '1' },
  );
  for (const value of [
    { data: { sku_id: '雪' }, tag: '3' },
    { data: null, tag: '1' },
    { data: null, tag: '2' },
    { data: { sku_id: 1 }, tag: '1' },
    { data: { sku: 'internal model field' }, tag: '1' },
    { data: {}, tag: 'default' },
  ])
    assert.throws(() => schema.parse(deserialize(value, schema)));
});

test('an invalid nested branch does not prevent a later union alternative', () => {
  const schema = z.union([
    z.object({ value: z.union([z.literal('a'), z.literal('b')]) }),
    z.object({ value: xjson(z.number(), { name: 'count' }) }),
  ]);
  assert.deepEqual(schema.parse(deserialize({ count: 3 }, schema)), {
    value: 3,
  });
  assert.throws(() => deserialize({ value: 3 }, schema));
});

test('discriminator dispatch keeps nested catch-all maps separate from the tag', () => {
  const schema = z.discriminatedUnion('kind', [
    z.object({
      kind: z.literal('pattern'),
      regex: xjson(z.string(), { name: 'expression' }),
    }),
    z.object({
      detail: xjson(
        z.object({
          extra: xjson(z.record(z.string(), z.number()), { flatten: true }),
        }),
        { flatten: true },
      ),
      kind: z.enum(['count', 'limit']),
      max: z.number(),
    }),
  ]);
  const wire = { hits: 1, kind: 'limit', max: 4 };
  const model = { detail: { extra: { hits: 1 } }, kind: 'limit', max: 4 };
  assert.deepEqual(deserialize(wire, schema), model);
  assert.deepEqual(serialize(model, schema), wire);
  const wrapped = z.object({
    rule: schema.nullish().transform(value => value ?? undefined),
  });
  const pattern = { rule: { kind: 'pattern', regex: '^a' } };
  const encoded = { rule: { expression: '^a', kind: 'pattern' } };
  assert.deepEqual(deserialize(encoded, wrapped), pattern);
  assert.deepEqual(serialize(pattern, wrapped), encoded);
  assert.equal(wrapped.parse({ rule: null }).rule, undefined);
  for (const invalid of [{ max: 4 }, { kind: 'other', max: 4 }]) {
    assert.equal(tryDeserialize(invalid, schema).ok, false);
    assert.throws(() => serialize(invalid, schema));
  }
  assert.throws(
    () => serialize({ ...model, detail: { extra: { kind: 1 } } }, schema),
    /reserved discriminator/,
  );
});
