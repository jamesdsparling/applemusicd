const { parseUri } = require("./uri");

function combinedResolver({ catalog, library }) {
  return {
    async resolve(uris) {
      const parsed = uris.map((u) => parseUri(u));
      const local = library?.catalogSongs?.(parsed.filter((p) => p.kind === "song").map((p) => p.id)) ?? new Map();
      const known = (p) => p.kind === "song" && local.has(p.id);
      const lib = parsed.filter((p) => p.library);
      const cat = parsed.filter((p) => !p.library && !known(p));
      const [libOut, catOut] = await Promise.all([
        lib.length ? library.expand(lib) : [],
        cat.length ? catalog.expand(cat) : [],
      ]);
      let li = 0;
      let ci = 0;
      return parsed.flatMap((p) => (p.library ? libOut[li++] : known(p) ? [local.get(p.id)] : catOut[ci++]));
    },
    search: (p) => catalog.search(p),
    album: async (p) => {
      const detail = await catalog.album(p);
      return library?.annotateAlbum ? library.annotateAlbum(detail) : detail;
    },
    artist: (p) => catalog.artist(p),
  };
}

module.exports = { combinedResolver };
