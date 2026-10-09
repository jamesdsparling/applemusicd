const { notFound } = require("./errors");

const SONG = /^am:song:(\d+)$/;

function parseSongUri(uri) {
  const m = SONG.exec(uri);
  if (!m) throw notFound(`unsupported uri ${JSON.stringify(uri)}; expected am:song:<catalog id>`);
  return m[1];
}

module.exports = { parseSongUri };
