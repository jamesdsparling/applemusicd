const { parseUri } = require("./uri");

const QUEUEABLE = new Set(["song", "library-song", "album", "library-album", "library-playlist"]);

function combinedResolver({ catalog, library }) {
  return {
    async resolve(uris) {
      const parsed = uris.map((u) => parseUri(u, QUEUEABLE));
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
    search: async (p) => {
      const r = await catalog.search(p);
      return library?.annotateResults ? library.annotateResults(r) : r;
    },
    album: async (p) => {
      const detail = await catalog.album(p);
      return library?.annotateAlbum ? library.annotateAlbum(detail) : detail;
    },
    artist: async (p) => {
      const detail = await catalog.artist(p);
      return library?.annotateArtist ? library.annotateArtist(detail) : detail;
    },
    annotate: (song) => (library?.annotateSong ? library.annotateSong(song) : song),
  };
}

module.exports = { combinedResolver };
