const { appleHeaders } = require("./headers");
const { sleep } = require("../core/util");

const AMP = "https://amp-api.music.apple.com";
const RETRIES = 3;
const BACKOFF_MS = 1000;
const MAX_WAIT_MS = 30_000;
const RETRYABLE = (status) => status === 429 || status >= 500;

const statusError = (message, status, retryAfter = null) => Object.assign(new Error(message), { status, retryAfter });

function retryAfterMs(res, now = Date.now()) {
  const value = res.headers?.get?.("retry-after");
  if (value == null || value === "") return null;
  const seconds = Number(value);
  if (Number.isFinite(seconds)) return Math.max(0, seconds * 1000);
  const at = Date.parse(value);
  return Number.isNaN(at) ? null : Math.max(0, at - now);
}

function backoff(attempt, hint, random = Math.random) {
  if (hint != null) return hint;
  const cap = BACKOFF_MS * 2 ** attempt;
  return Math.round(cap / 2 + (random() * cap) / 2);
}

function unreachableDelay(attempt, { random = Math.random } = {}) {
  return attempt < RETRIES ? backoff(attempt, null, random) : null;
}

function retryDelay(res, attempt, { now = Date.now, random = Math.random } = {}) {
  if (!RETRYABLE(res.status) || attempt >= RETRIES) return null;
  const wait = backoff(attempt, retryAfterMs(res, now()), random);
  return wait <= MAX_WAIT_MS ? wait : null;
}

class AmpClient {
  constructor({ tokens, userToken, fetch = globalThis.fetch, log = () => {}, delay = sleep, now = Date.now, random = Math.random }) {
    this.tokens = tokens;
    this.userToken = userToken;
    this.fetch = fetch;
    this.log = log;
    this.delay = delay;
    this.now = now;
    this.random = random;
  }

  async request(method, path, query = {}) {
    const url = new URL(`${AMP}${path}`);
    for (const [k, v] of Object.entries(query)) url.searchParams.set(k, v);
    let unauthorized = false;
    for (let attempt = 0; ; attempt++) {
      const user = this.userToken();
      if (!user) throw statusError("not signed in to Apple Music", 401);
      const token = await this.tokens.get();
      let res;
      try {
        res = await this.fetch(url, {
          method,
          headers: appleHeaders(url.href, { Authorization: `Bearer ${token}`, "Music-User-Token": user }),
          signal: AbortSignal.timeout(15_000),
        });
      } catch (e) {
        const wait = unreachableDelay(attempt, this);
        if (wait == null) throw statusError(`Apple Music API unreachable: ${e.message ?? e}`, null);
        this.log(`library request failed (${e.message ?? e}), retrying in ${wait} ms`);
        await this.delay(wait);
        continue;
      }
      if (res.status === 401 && !unauthorized) {
        unauthorized = true;
        this.log("library request unauthorized, refreshing developer token");
        await this.tokens.refresh();
        continue;
      }
      const wait = retryDelay(res, attempt, this);
      if (wait != null) {
        if (res.status === 429) this.log(`library request rate limited, retrying in ${wait} ms`);
        await this.delay(wait);
        continue;
      }
      const text = await res.text();
      if (!res.ok)
        throw statusError(`HTTP ${res.status}: ${text.slice(0, 200)}`, res.status, res.status === 429 ? retryAfterMs(res, this.now()) : null);
      return text ? JSON.parse(text) : null;
    }
  }

  api(path, query) {
    return this.request("GET", path, query);
  }
}

module.exports = { AmpClient, retryDelay, retryAfterMs, unreachableDelay };
