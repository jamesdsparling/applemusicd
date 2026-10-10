const test = require("node:test");
const assert = require("node:assert/strict");
const { AmpClient } = require("../src/apple/client");

const reply = (status, body = "") => ({ status, ok: status < 400, text: async () => body });

function setup(responses, userToken = "user") {
  const calls = [];
  const refreshes = [];
  const fetch = async (url, init) => {
    calls.push({ url: String(url), init });
    return responses.shift();
  };
  const tokens = { get: async () => "dev", refresh: async () => refreshes.push(1) };
  const client = new AmpClient({ tokens, userToken: () => userToken, fetch, delay: async () => {} });
  return { client, calls, refreshes };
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
