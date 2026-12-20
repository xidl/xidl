import { readFileSync } from 'node:fs';
import { tryDeserialize } from 'xidl-typescript-codec';
import { ProbeSchema } from './json_schema_conformance.zod';

for (const path of process.argv.slice(2)) {
  const input = JSON.parse(readFileSync(path, 'utf8'));
  const decoded = tryDeserialize(input, ProbeSchema);
  const valid = decoded.ok && ProbeSchema.safeParse(decoded.value).success;
  console.log(`${valid ? 'accept' : 'reject'} ${path}`);
}
