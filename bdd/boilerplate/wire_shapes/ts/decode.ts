import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { deserialize, serialize, tryDeserialize } from 'xidl-typescript-codec';
import { ProbeSchema } from './probe.zod';

for (const path of process.argv.slice(2)) {
  const input = JSON.parse(readFileSync(path, 'utf8'));
  const decoded = tryDeserialize(input, ProbeSchema);
  const result = decoded.ok ? ProbeSchema.safeParse(decoded.value) : undefined;
  if (result?.success) {
    const wire = serialize(result.data, ProbeSchema);
    for (const [key, value] of Object.entries(wire)) {
      assert.deepEqual(value, input[key], `${path}: changed ${key}`);
    }
    const roundTrip = ProbeSchema.parse(deserialize(wire, ProbeSchema));
    assert.deepEqual(serialize(roundTrip, ProbeSchema), wire);
    console.log(`accept ${path}`);
  } else {
    console.log(`reject ${path}`);
  }
}
