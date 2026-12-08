import test from 'node:test';
import assert from 'node:assert/strict';
import { createQueue } from '../js/onlinequeue.js';

test('batch deduplicates authorized tracks, runs serially and retries failures in the original format', async () => {
  const calls = [];
  let pending;
  const queue = createQueue(async ({track, format}) => {
    calls.push([track.id, format]);
    if (calls.length === 1) await new Promise(resolve => { pending = resolve; });
    if (calls.length === 2) throw Error('network');
  }, () => {});
  const tracks = [{ id: '1', allowed: true }, { id: '2', allowed: true }, { id: '3', allowed: false }];
  const batch = queue.add(tracks, 'flac');
  queue.add(tracks, 'flac');
  queue.progress({ id: '1', format: 'flac', bytes: 12, total: 100 });
  assert.equal(queue.jobs.get('1:flac').bytes, 12);
  assert.equal(queue.jobs.get('2:flac').status, 'queued');
  pending();
  await batch;
  assert.equal(queue.jobs.get('2:flac').status, 'failed');
  await queue.retry('2:flac');
  assert.equal(queue.jobs.get('2:flac').status, 'done');
  assert.deepEqual(calls, [['1','flac'], ['2','flac'], ['2','flac']]);
});
