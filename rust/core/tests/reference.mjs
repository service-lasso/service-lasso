// Reference-only oracle. The native engine and supervisor never load Node.
import {deepStrictEqual,ok} from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {generateServiceLockfile} from '../../../dist/runtime/lockfile/service-lockfile.js';
import {discoverServices} from '../../../dist/runtime/discovery/discoverServices.js';

const root = fileURLToPath(new URL('../../../services/', import.meta.url));
const manifests = await discoverServices(root);
const expected = generateServiceLockfile(manifests);
const actual = JSON.parse(execFileSync(process.argv[2], ['lock', root], {encoding:'utf8'}));
ok(Number.isFinite(Date.parse(actual.generatedAt)));
delete actual.generatedAt;
delete expected.generatedAt;
deepStrictEqual(actual, expected);
console.log(`Matched ${actual.services.length} lockfile records for ${manifests.length} services`);
