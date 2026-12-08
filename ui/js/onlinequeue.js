// One transfer at a time. Preserve the selected format and track across searches and retries.
export function createQueue(download, changed) {
  const jobs = new Map();
  let running = false;
  const key = (id, format) => id + ':' + format;
  async function run() {
    if (running) return;
    running = true;
    try {
      for (;;) {
        const job = [...jobs.values()].find(j => j.status === 'queued');
        if (!job) break;
        job.status = 'downloading';
        changed();
        try {
          await download(job);
          job.status = 'done';
        } catch (error) {
          job.status = 'failed';
          job.error = String(error);
        }
        changed();
      }
    } finally { running = false; }
  }
  return {
    jobs,
    add(tracks, format) {
      for (const track of tracks) {
        const k = key(track.id, format);
        if (track.allowed === true && !jobs.has(k)) jobs.set(k, { track, format, status: 'queued', bytes: 0 });
      }
      changed();
      return run();
    },
    retry(k) {
      const j = jobs.get(k);
      if (j?.status === 'failed') Object.assign(j, { status: 'queued', bytes: 0, total: null });
      return run();
    },
    progress({ id, format, bytes, total }) {
      const j = jobs.get(key(id, format));
      if (j?.status === 'downloading') { Object.assign(j, { bytes, total }); changed(); }
    },
  };
}
