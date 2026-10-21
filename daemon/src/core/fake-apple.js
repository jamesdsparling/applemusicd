const ARTISTS = ["The Beatles", "ABBA", "Daft Punk", "Ólafur Arnalds", "the xx", "Zero 7", "Tchaikovsky"];
const ALBUMS = 30;
const TRACKS = 3;

const ref = (type, id, attributes) => ({ data: id == null ? [] : [{ id, type, ...(attributes ? { attributes } : {}) }] });

function fakeAppleLibrary({ albums: albumCount = ALBUMS, applyAfter = 0 } = {}) {
  const artists = ARTISTS.map((name, i) => ({
    id: `r.${i + 1}`,
    type: "library-artists",
    attributes: { name, inFavorites: i % 2 === 0 },
    relationships: { catalog: ref("artists", String(100 + i), { name, artwork: { url: `art/artist${i + 1}/{w}x{h}` } }) },
  }));
  const albums = [];
  const songs = [];
  for (let n = 1; n <= albumCount; n++) {
    const artist = artists[n % artists.length];
    const upload = n === albumCount;
    albums.push({
      id: `l.${n}`,
      type: "library-albums",
      attributes: {
        name: `Album ${String(n).padStart(2, "0")}`,
        artistName: artist.attributes.name,
        artwork: { url: `art/album${n}/{w}x{h}` },
        dateAdded: `2026-01-${String(n).padStart(2, "0")}T00:00:00Z`,
        releaseDate: `${1970 + n}-01-01`,
        trackCount: TRACKS,
        inFavorites: n % 3 === 0,
      },
      relationships: { catalog: ref("albums", upload ? null : String(n)), artists: ref("library-artists", artist.id) },
    });
    for (let t = 1; t <= TRACKS; t++) {
      const id = `i.${n}0${t}`;
      songs.push({
        id,
        type: "library-songs",
        attributes: {
          name: `Song ${n}.${t}`,
          artistName: artist.attributes.name,
          albumName: `Album ${String(n).padStart(2, "0")}`,
          durationInMillis: 180000,
          trackNumber: t,
          discNumber: 1,
          inFavorites: t === 1 && n % 2 === 0,
          playParams: upload ? { id, kind: "song", isLibrary: true } : { id, kind: "song", isLibrary: true, catalogId: `${n}0${t}` },
          dateAddedRank: n,
        },
        relationships: { albums: ref("library-albums", `l.${n}`), artists: ref("library-artists", artist.id) },
      });
    }
  }
  const playlists = [1, 2].map((n) => ({
    id: `p.${n}`,
    type: "library-playlists",
    attributes: { name: `Playlist ${n}`, description: n === 1 ? { standard: "First" } : undefined },
  }));
  const playlistTracks = { "p.1": songs.slice(0, 5), "p.2": songs.slice(10, 12) };

  const pins = [{ ...playlists[0], meta: { libraryPin: { action: "drillIn" } } }];
  const state = { pins, artists, albums, songs, playlists, playlistTracks, failures: new Map(), requests: [], deferred: [] };

  const added = (item) => item.attributes.dateAdded ?? `2026-01-${String(item.attributes.dateAddedRank).padStart(2, "0")}`;

  function list(items, query) {
    let out = [...items];
    if (query["filter[inFavorites]"] === "true") out = out.filter((i) => i.attributes.inFavorites);
    if (query.ids) {
      const ids = String(query.ids).split(",");
      out = out.filter((i) => ids.includes(i.id));
    }
    if (query.sort === "-dateAdded") out.sort((a, b) => added(b).localeCompare(added(a)));
    const offset = Number(query.offset ?? 0);
    const limit = Number(query.limit ?? 25);
    const data = out.slice(offset, offset + limit);
    return { data, ...(offset + limit < out.length ? { next: `?offset=${offset + limit}` } : {}), meta: { total: out.length } };
  }

  const one = (items, id) => {
    const item = items.find((i) => i.id === id);
    if (!item) throw Object.assign(new Error(`no ${id}`), { status: 404 });
    return item;
  };

  async function get(path, query = {}) {
    for (const d of state.deferred.slice()) if (--d.lists <= 0) (state.deferred.splice(state.deferred.indexOf(d), 1), d.apply());
    state.requests.push([path, { ...query }]);
    const key = `${path}@${query.offset ?? 0}`;
    const fail = state.failures.get(key);
    if (fail) {
      if (fail.times-- <= 0) state.failures.delete(key);
      else if (fail.empty) return { data: [], meta: { total: 0 } };
      else throw Object.assign(new Error(fail.message ?? "fake failure"), { status: fail.status ?? 500 });
    }
    if (path === "/v1/me/library/pins") return { data: state.pins, meta: { total: state.pins.length } };
    const m = path.match(/^\/v1\/me\/library\/(songs|albums|artists|playlists)(?:\/([^/]+)(?:\/(tracks|albums))?)?$/);
    if (!m) throw Object.assign(new Error(`no route ${path}`), { status: 404 });
    const [, kind, id, sub] = m;
    const items = state[kind];
    if (!id) return list(items, query);
    const item = one(items, id);
    if (!sub) return { data: [item] };
    if (kind === "albums") return list(state.songs.filter((s) => s.relationships.albums.data[0]?.id === id), query);
    if (kind === "artists") return list(state.albums.filter((a) => a.relationships.artists.data[0]?.id === id), query);
    if (kind === "playlists") return list(state.playlistTracks[id] ?? [], query);
    throw Object.assign(new Error(`no route ${path}`), { status: 404 });
  }

  let additions = 0;

  function libraryWrite(method, path, query) {
    if (method === "POST" && path === "/v1/me/library") {
      const [[key, catalogId]] = Object.entries(query);
      const now = `2026-12-${String(++additions).padStart(2, "0")}T00:00:00Z`;
      const apply = () => add(key, catalogId, now);
      if (applyAfter > 0) state.deferred.push({ apply, lists: applyAfter });
      else apply();
      return null;
    }
    const pin = path.match(/^\/v1\/me\/library\/pins\/([^/]+)$/);
    if (pin) {
      const [, id] = pin;
      if (method === "DELETE") state.pins = state.pins.filter((p) => p.id !== id);
      else if (!state.pins.some((p) => p.id === id)) {
        if (state.pins.length >= 6) throw Object.assign(new Error("Pins limit exceeded"), { status: 400 });
        const item = [...state.albums, ...state.artists, ...state.playlists].find((i) => i.id === id);
        if (!item) throw Object.assign(new Error(`no ${id}`), { status: 404 });
        state.pins.push({ ...item, meta: { libraryPin: { action: "drillIn" } } });
      }
      return null;
    }
    const m = path.match(/^\/v1\/me\/library\/(songs|albums)\/([^/]+)$/);
    if (method === "DELETE" && m) {
      const [, kind, id] = m;
      one(state[kind], id);
      state[kind] = state[kind].filter((i) => i.id !== id);
      if (kind === "albums") state.songs = state.songs.filter((s) => s.relationships.albums.data[0]?.id !== id);
      return null;
    }
    throw Object.assign(new Error("no route"), { status: 404 });
  }

  function add(key, catalogId, now) {
    if (key.includes("albums")) {
        state.albums.push({
          id: `l.add${catalogId}`,
          type: "library-albums",
          attributes: { name: `Added Album ${catalogId}`, artistName: "ABBA", dateAdded: now, inFavorites: false },
          relationships: { catalog: ref("albums", catalogId), artists: ref("library-artists", "r.2") },
        });
      } else {
        state.songs.push({
          id: `i.add${catalogId}`,
          type: "library-songs",
          attributes: {
            name: `Added ${catalogId}`,
            artistName: "ABBA",
            dateAddedRank: 99,
            playParams: { id: `i.add${catalogId}`, kind: "song", catalogId },
          },
          relationships: { albums: ref("library-albums", null), artists: ref("library-artists", "r.2") },
        });
      }
  }

  async function write(method, path, query) {
    state.requests.push([`${method} ${path}`, { ...query }]);
    if (path !== "/v1/me/favorites") return libraryWrite(method, path, query);
    const [[key, id]] = Object.entries(query);
    const favourite = method === "POST";
    const match = (item) =>
      item.id === id ||
      item.relationships?.catalog?.data?.[0]?.id === id ||
      item.attributes?.playParams?.catalogId === id;
    const pool = key.includes("albums") ? state.albums : key.includes("artists") ? state.artists : state.songs;
    for (const item of pool) if (match(item)) item.attributes.inFavorites = favourite;
    return null;
  }

  return { get, write, state };
}

module.exports = { fakeAppleLibrary };
