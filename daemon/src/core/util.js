const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function pool(tasks, n) {
  const results = new Array(tasks.length);
  let next = 0;
  await Promise.all(
    Array.from({ length: Math.min(n, tasks.length) }, async () => {
      while (next < tasks.length) {
        const i = next++;
        results[i] = await tasks[i]();
      }
    }),
  );
  return results;
}

async function listAll(fetchPage, { size = 100, max = Infinity, concurrency = 4 } = {}) {
  const first = await fetchPage(0);
  const pages = [first];
  const total = first?.meta?.total ?? null;
  if (total != null) {
    const offsets = [];
    for (let o = size; o < Math.min(total, max); o += size) offsets.push(o);
    pages.push(...(await pool(offsets.map((o) => () => fetchPage(o, true)), concurrency)));
  } else {
    for (let o = size, body = first; body?.next && o < max; o += size) {
      body = await fetchPage(o, false);
      pages.push(body);
    }
  }
  return { items: pages.flatMap((p) => p?.data ?? []), total };
}

const trackOrder = (a, b) =>
  (a.disc_number ?? 1) - (b.disc_number ?? 1) || (a.track_number ?? 0) - (b.track_number ?? 0);

module.exports = { sleep, pool, listAll, trackOrder };
