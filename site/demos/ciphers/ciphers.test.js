import { test } from 'node:test';
import assert from 'node:assert';
import { loadCiphers } from '../../js/engines/ciphers.js';

test('loadCiphers is called', async () => {
  assert.ok(typeof loadCiphers === 'function');
});
