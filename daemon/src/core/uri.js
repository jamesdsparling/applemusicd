const { notFound } = require("./errors");

const URI = /^am:(song|album):(\d+)$/;

function parseUri(uri) {
  const m = URI.exec(uri);
  if (!m) throw notFound(`unsupported uri ${JSON.stringify(uri)}; expected am:song:<id> or am:album:<id>`);
  return { kind: m[1], id: m[2] };
}

function parseSongUri(uri) {
  const { kind, id } = parseUri(uri);
  if (kind !== "song") throw notFound(`expected a song uri, got ${JSON.stringify(uri)}`);
  return id;
}

const songUri = (id) => `am:song:${id}`;
const albumUri = (id) => `am:album:${id}`;

module.exports = { parseUri, parseSongUri, songUri, albumUri };
