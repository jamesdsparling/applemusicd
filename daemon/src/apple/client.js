const { appleHeaders } = require("./headers");
const { sleep } = require("../core/util");

const AMP = "https://amp-api.music.apple.com";
const RETRIES = 3;
const RETRYABLE = (status) => status === 429 || status >= 500;

const statusError = (message, status) => Object.assign(new Error(message), { status });

class AmpClient {
  constructor({ tokens, userToken, fetch = globalThis.fetch, log = () => {}, delay = sleep }) {
    this.tokens = tokens;
    this.userToken = userToken;
    this.fetch = fetch;
    this.log = log;
    this.delay = delay;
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
        throw statusError(`Apple Music API unreachable: ${e.message ?? e}`, null);
      }
      if (res.status === 401 && !unauthorized) {
        unauthorized = true;
        this.log("library request unauthorized, refreshing developer token");
        await this.tokens.refresh();
        continue;
      }
      if (RETRYABLE(res.status) && attempt < RETRIES) {
        await this.delay(1000 * (attempt + 1));
        continue;
      }
      const text = await res.text();
      if (!res.ok) throw statusError(`HTTP ${res.status}: ${text.slice(0, 200)}`, res.status);
      return text ? JSON.parse(text) : null;
    }
  }

  api(path, query) {
    return this.request("GET", path, query);
  }
}

module.exports = { AmpClient };
