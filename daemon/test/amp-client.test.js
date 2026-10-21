const test = require("node:test");
const assert = require("node:assert/strict");
const { AmpClient } = require("../src/apple/client");

const reply = (status, body = "", headers = {}) => ({ status, ok: status < 400, headers: new Headers(headers), text: async () => body });

function setup(responses, userToken = "user", { random = () => 0.5 } = {}) {
  const calls = [];
  const refreshes = [];
  const fetch = async (url, init) => {
    calls.push({ url: String(url), init });
    const r = responses.shift();
    if (r instanceof Error) throw r;
    return r;
  };
  const tokens = { get: async () => "dev", refresh: async () => refreshes.push(1) };
  const delays = [];
  const delay = async (ms) => delays.push(ms);
  const client = new AmpClient({ tokens, userToken: () => userToken, fetch, delay, now: () => 1_000_000, random });
  return { client, calls, refreshes, delays };
}

test("sends both tokens and the Apple origin to amp-api", async () => {
  const { client, calls } = setup([reply(200, '{"data":[]}')]);
  const body = await client.api("/v1/me/library/songs", { limit: 5 });
  assert.deepEqual(body, { data: [] });
  assert.equal(calls[0].url, "https://amp-api.music.apple.com/v1/me/library/songs?limit=5");
  assert.equal(calls[0].init.headers.Authorization, "Bearer dev");
  assert.equal(calls[0].init.headers["Music-User-Token"], "user");
  assert.equal(calls[0].init.headers.Origin, "https://music.apple.com");
});

test("fails with 401 when no user token is known", async () => {
  const { client, calls } = setup([], null);
  await assert.rejects(client.api("/v1/me/library/songs"), { status: 401 });
  assert.equal(calls.length, 0);
});

test("retries 5xx and refreshes the developer token once on 401", async () => {
  const { client, refreshes } = setup([reply(503), reply(401), reply(200, "{}")]);
  assert.deepEqual(await client.request("GET", "/v1/x"), {});
  assert.equal(refreshes.length, 1);
});

test("empty bodies (204) resolve to null and errors carry the status", async () => {
  const { client } = setup([reply(204), reply(400, "bad")]);
  assert.equal(await client.request("DELETE", "/v1/me/favorites"), null);
  await assert.rejects(client.request("DELETE", "/v1/me/favorites"), { status: 400 });
});

test("backs off exponentially with jitter and gives up with the status after three retries", async () => {
  const { client, calls, delays } = setup([reply(429), reply(503), reply(429), reply(429)]);
  await assert.rejects(client.request("GET", "/v1/x"), { status: 429, retryAfter: null });
  assert.equal(calls.length, 4);
  assert.deepEqual(delays, [750, 1500, 3000]);
  const low = setup([reply(500), reply(500), reply(200, "{}")], "user", { random: () => 0 });
  await low.client.request("GET", "/v1/x");
  assert.deepEqual(low.delays, [500, 1000]);
});

test("honours Retry-After in seconds or as a date", async () => {
  const { client, delays } = setup([
    reply(429, "", { "Retry-After": "7" }),
    reply(503, "", { "Retry-After": new Date(1_000_000 + 4000).toUTCString() }),
    reply(200, "{}"),
  ]);
  await client.request("GET", "/v1/x");
  assert.deepEqual(delays, [7000, 4000]);
});

test("a Retry-After beyond the wait limit fails at once and carries the hint", async () => {
  const { client, calls, delays } = setup([reply(429, "", { "Retry-After": "600" })]);
  await assert.rejects(client.request("GET", "/v1/x"), { status: 429, retryAfter: 600_000 });
  assert.equal(calls.length, 1);
  assert.deepEqual(delays, []);
});

test("network failures and timeouts are retried with backoff, then fail without a status", async () => {
  const { client, calls, delays } = setup([new Error("timeout"), reply(200, "{}")]);
  assert.deepEqual(await client.request("GET", "/v1/x"), {});
  assert.equal(calls.length, 2);
  assert.deepEqual(delays, [750]);
  const down = setup([new Error("a"), new Error("b"), new Error("c"), new Error("d")]);
  await assert.rejects(down.client.request("GET", "/v1/x"), { status: null, message: /unreachable: d/ });
  assert.deepEqual(down.delays, [750, 1500, 3000]);
});
