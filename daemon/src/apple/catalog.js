const { appleHeaders } = require("./headers");
const { parseSongUri } = require("../core/uri");
const { RpcError, codes, notFound } = require("../core/errors");

const API = "https://api.music.apple.com/v1";
const BATCH = 100;

function toEntry(uri, song) {
  const a = song.attributes ?? {};
  return {
    uri,
    catalog_id: song.id,
    title: a.name ?? song.id,
    artist: a.artistName ?? "",
    album: a.albumName ?? null,
    duration_ms: a.durationInMillis ?? null,
    artwork_url: a.artwork?.url ?? null,
    explicit: a.contentRating === "explicit",
  };
}

class CatalogResolver {
  constructor({ tokens, storefront, fetch = globalThis.fetch, log = () => {} }) {
    this.tokens = tokens;
    this.storefront = storefront;
    this.fetch = fetch;
    this.log = log;
    this.cache = new Map();
  }

  async request(url) {
    for (let attempt = 0; ; attempt++) {
      const token = await this.tokens.get();
      let res;
      try {
        res = await this.fetch(url, {
          headers: appleHeaders(url, { Authorization: `Bearer ${token}` }),
          signal: AbortSignal.timeout(15_000),
        });
      } catch (e) {
        throw new RpcError(codes.upstream, `Apple Music API unreachable: ${e.message ?? e}`);
      }
      if (res.status === 401 && attempt === 0) {
        this.log("catalog request unauthorized, refreshing developer token");
        await this.tokens.refresh();
        continue;
      }
      if (!res.ok) throw new RpcError(codes.upstream, `Apple Music API returned ${res.status}`);
      return res.json();
    }
  }

  async fetchSongs(ids) {
    const storefront = await this.storefront();
    for (let i = 0; i < ids.length; i += BATCH) {
      const chunk = ids.slice(i, i + BATCH);
      const body = await this.request(`${API}/catalog/${storefront}/songs?ids=${chunk.join(",")}`);
      for (const song of body.data ?? []) this.cache.set(song.id, song);
    }
  }

  async resolve(uris) {
    const ids = uris.map(parseSongUri);
    const missing = [...new Set(ids.filter((id) => !this.cache.has(id)))];
    if (missing.length) await this.fetchSongs(missing);
    const unknown = [...new Set(ids.filter((id) => !this.cache.has(id)))];
    if (unknown.length) throw notFound(`not in the catalog: ${unknown.join(", ")}`);
    return uris.map((uri, i) => toEntry(uri, this.cache.get(ids[i])));
  }
}

module.exports = { CatalogResolver, toEntry };
