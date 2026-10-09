const { notFound } = require("./errors");

const KINDS = ["song", "library-song", "album", "library-album", "artist", "library-artist", "library-playlist"];
const URI = /^am:([a-z-]+):([A-Za-z0-9._-]+)$/;
const PLAYABLE = new Set(["song", "library-song", "album", "library-album"]);

function parseUri(uri, allowed = PLAYABLE) {
  const m = URI.exec(uri);
  if (!m || !KINDS.includes(m[1]) || !allowed.has(m[1]))
    throw notFound(`unsupported uri ${JSON.stringify(uri)}; expected one of ${[...allowed].map((k) => `am:${k}:<id>`).join(", ")}`);
  return { kind: m[1], id: m[2], library: m[1].startsWith("library-") };
}

const uriOf = (kind, id) => (id == null ? null : `am:${kind}:${id}`);

module.exports = { parseUri, uriOf, PLAYABLE };
