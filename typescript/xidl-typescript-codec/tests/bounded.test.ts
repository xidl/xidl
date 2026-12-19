import assert from 'node:assert/strict';
import test from 'node:test';
import { z } from 'zod';
import {
  boundedString,
  codePointLength,
  deserialize,
  serialize,
} from '../src/index.js';

test('codePointLength counts non-BMP characters as single Unicode scalar values', () => {
  assert.equal(codePointLength(''), 0);
  assert.equal(codePointLength('abc'), 3);
  assert.equal(codePointLength('😀'), 1);
  assert.equal(codePointLength('a😀🚀b'), 4);
  assert.equal(codePointLength('e\u0301'), 2);
});

test('boundedString enforces Unicode scalar limits for strict, coerced, and record schemas', () => {
  const strictSchema = boundedString(2);
  assert.equal(strictSchema.safeParse('').success, true);
  assert.equal(strictSchema.safeParse('ab').success, true);
  assert.equal(strictSchema.safeParse('😀🚀').success, true);

  for (const oversized of ['abc', '😀🚀!']) {
    const failed = strictSchema.safeParse(oversized);
    assert.equal(failed.success, false, oversized);
    assert.equal(
      failed.error.issues[0]?.message,
      'string length exceeds maximum 2',
    );
  }
  const nonString = strictSchema.safeParse(123);
  assert.equal(nonString.success, false);
  assert.equal(nonString.error.issues[0]?.code, 'invalid_type');

  const zeroSchema = boundedString(0);
  assert.equal(zeroSchema.safeParse('').success, true);
  for (const nonEmpty of ['a', '😀']) {
    const failed = zeroSchema.safeParse(nonEmpty);
    assert.equal(failed.success, false, nonEmpty);
    assert.equal(
      failed.error.issues[0]?.message,
      'string length exceeds maximum 0',
    );
  }

  const coercedSchema = boundedString(2, z.coerce.string());
  assert.equal(coercedSchema.safeParse('😀🚀').success, true);
  const coercedOverflow = coercedSchema.safeParse('😀🚀!');
  assert.equal(coercedOverflow.success, false);
  assert.equal(
    coercedOverflow.error.issues[0]?.message,
    'string length exceeds maximum 2',
  );
  const coercedNum = coercedSchema.safeParse(42);
  assert.equal(coercedNum.success, true);
  assert.equal(coercedNum.data, '42');
  const coercedNumOverflow = coercedSchema.safeParse(100);
  assert.equal(coercedNumOverflow.success, false);
  assert.equal(
    coercedNumOverflow.error.issues[0]?.message,
    'string length exceeds maximum 2',
  );

  const objectSchema = z.object({
    name: boundedString(3),
    tags: z.record(boundedString(2), boundedString(2)),
  });
  const valid = { name: 'a😀b', tags: { '🚀': '😀😁' } };
  assert.deepEqual(objectSchema.parse(deserialize(valid, objectSchema)), valid);
  assert.deepEqual(serialize(valid, objectSchema), valid);

  const badName = objectSchema.safeParse({ name: 'a😀bc', tags: {} });
  assert.equal(badName.success, false);
  assert.deepEqual(badName.error.issues[0]?.path, ['name']);
  assert.equal(
    badName.error.issues[0]?.message,
    'string length exceeds maximum 3',
  );

  const badKey = objectSchema.safeParse({ name: 'ok', tags: { '🚀ab': 'ok' } });
  assert.equal(badKey.success, false);
  const keyIssue = badKey.error.issues[0];
  if (keyIssue?.code !== 'invalid_key') {
    assert.fail(`expected invalid_key issue, got ${keyIssue?.code}`);
  }
  assert.deepEqual(keyIssue.path, ['tags', '🚀ab']);
  assert.equal(keyIssue.issues[0]?.message, 'string length exceeds maximum 2');

  const badValue = objectSchema.safeParse({
    name: 'ok',
    tags: { '🚀': '😀😁!' },
  });
  assert.equal(badValue.success, false);
  assert.deepEqual(badValue.error.issues[0]?.path, ['tags', '🚀']);
  assert.equal(
    badValue.error.issues[0]?.message,
    'string length exceeds maximum 2',
  );
});
