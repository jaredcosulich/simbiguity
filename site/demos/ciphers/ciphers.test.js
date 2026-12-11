import { test } from 'node:test';
import assert from 'node:assert';
import { loadCiphers } from '../../js/engines/ciphers.js';

// Verifies loadCiphers is exported as a callable function by the ciphers bridge.
test('loadCiphers is called', async () => {
  assert.ok(typeof loadCiphers === 'function');
});
