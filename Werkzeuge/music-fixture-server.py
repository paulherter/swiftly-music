#!/usr/bin/env python3
"""Local Subsonic-compatible fixture server for the Swiftly Music UI tests.

Fixed catalog, fixed order, no randomness: Start's tiles and rails are identical on every launch (the public
demo.navidrome.org changes under the tests). Standard library only.

    python3 Werkzeuge/music-fixture-server.py [--port 47533]

Account: user "fixture", password "fixture" (token or plain-password auth). Songs are short sine tones (WAV,
Range supported), covers are generated PNG gradients. Playlists, stars and the play queue live in memory and
start identical on every server start.
"""
import argparse, hashlib, http.client, io, json, math, os, re, struct, sys, threading, time, wave, zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

USER, PASSWORD = "fixture", "fixture"
FOLDER = "1"
CREATED = "2026-01-01T00:00:00.000000000Z"

# ---- the fixed catalog ------------------------------------------------------------------------------------------
ARTISTS = ["Alba Marin", "Bruno Keller", "Cora Lind", "Dr. Quandary", "Dario Voss", "Elin Roth", "Finn Aster", "Gwen Hale", "Hugo Pell"]
GENRES = ["Pop", "Rock", "Jazz", "Electronic"]
ALBUM_TITLES = [
    "Morning Glass", "Paper Harbour", "Low Tide Radio", "Copper Sky", "Velvet Static", "Northern Lights Out",
    "Small Hours", "Glass Orchard", "Night Bus", "Salt and Neon", "Quiet Machines", "Open Window",
    "Slow Fire", "Blue Hour", "Afterglow Club", "Paper Moons",
]
SONG_WORDS = ["Echo", "Harbor", "Lantern", "Signal", "River", "Static", "Window", "Orbit", "Velvet", "Ember"]


def build():
    artists, albums, songs = [], [], []
    for i, name in enumerate(ARTISTS):
        artists.append({"id": f"ar{i + 1}", "name": name, "albums": []})
    for i, title in enumerate(ALBUM_TITLES):
        art = artists[i % len(artists)]
        aid = f"al{i + 1}"
        n = 4 + (i % 3)  # 4..6 songs
        album = {"id": aid, "name": title, "artist": art["name"], "artistId": art["id"], "year": 2008 + i,
                 "genre": GENRES[i % len(GENRES)], "songs": [], "index": i}
        for t in range(n):
            sid = f"s{i + 1}-{t + 1}"
            dur = 40 + ((i * 7 + t * 5) % 5) * 10  # 40..80 s, fixed
            song = {"id": sid, "title": f"{SONG_WORDS[(i + t) % len(SONG_WORDS)]} {t + 1}", "album": title, "albumId": aid,
                    "artist": art["name"], "artistId": art["id"], "track": t + 1, "year": album["year"], "duration": dur,
                    "genre": album["genre"], "freq": 220.0 * 2 ** (((i * 3 + t * 2) % 12) / 12.0)}
            album["songs"].append(song)
            songs.append(song)
        album["duration"] = sum(s["duration"] for s in album["songs"])
        art["albums"].append(album)
        albums.append(album)
    return artists, albums, songs


ARTISTS_, ALBUMS, SONGS = build()
SONG_BY_ID = {s["id"]: s for s in SONGS}
ALBUM_BY_ID = {a["id"]: a for a in ALBUMS}
ARTIST_BY_ID = {a["id"]: a for a in ARTISTS_}

STATE_LOCK = threading.Lock()


def grow(count):
    """A long library for measuring lists (`--more-songs`); the tests' own albums stay as they are."""
    for i in range(count // 10):
        art = ARTISTS_[i % len(ARTISTS_)]
        album = {"id": f"big{i + 1}", "name": f"Archive {i + 1:04d}", "artist": art["name"], "artistId": art["id"], "year": 1990 + i % 30,
                 "genre": GENRES[i % len(GENRES)], "songs": [], "index": i % len(ALBUM_TITLES)}
        for t in range(10):
            song = {"id": f"b{i + 1}-{t + 1}", "title": f"{SONG_WORDS[(i + t) % len(SONG_WORDS)]} {i + 1}.{t + 1}", "album": album["name"],
                    "albumId": album["id"], "artist": art["name"], "artistId": art["id"], "track": t + 1, "year": album["year"],
                    "duration": 60, "genre": album["genre"], "freq": 220.0}
            album["songs"].append(song)
            SONGS.append(song)
            SONG_BY_ID[song["id"]] = song
        album["duration"] = 600
        art["albums"].append(album)
        ALBUMS.append(album)
        ALBUM_BY_ID[album["id"]] = album


def shrink():
    """Back to the tests' own albums."""
    SONGS[:] = [s for s in SONGS if not s["albumId"].startswith("big")]
    ALBUMS[:] = [a for a in ALBUMS if not a["id"].startswith("big")]
    for art in ARTISTS_:
        art["albums"][:] = [a for a in art["albums"] if not a["id"].startswith("big")]
    for table in (SONG_BY_ID, ALBUM_BY_ID):
        for key in [k for k in table if k.startswith("b")]:
            del table[key]


LONG_NAME = "A Long Way Back Into The Hills And Everything We Left Behind Up There"
BARE = set()  # albums without a cover
COVERS = {}  # cover id without its prefix -> (content type, bytes); only with --covers

# `--covers DIR` (a folder of your own, public-domain art): real pictures and the names that go with them,
# for pictures shown to people. The album "Karneval" has no cover. One playlist has a picture that is not square, one has none (the app draws its mosaic).
COVER_ALBUMS = [("Nachtlicht", "nachtlicht"), ("Oktober", "oktober"), ("Inseln", "inseln"), ("Rotes Licht", "rotes-licht"), ("Mondmeer", "mondmeer"),
                ("Zwei Fische", "zwei-fische"), ("Falter", "falter"), ("Weiß", "weiss"), ("Estragon", "estragon"), ("Iris", "iris"),
                ("Der lange Weg zurück ins Bergland und alles, was wir dort vergessen haben", "bergland"), ("Drehung", "drehung"),
                ("Karneval", "karneval"), ("Prozession", "prozession"), ("Bernstein", "bernstein"), ("Goldzimmer", "goldzimmer")]
COVER_ARTISTS = ["k-ada", "k-jonas", "k-dora", "k-lore", "k-tilda", "k-marlene"]
COVER_PLAYLISTS = [("pl1", "Sonntagmorgen", "fertig/pl-morgens.jpg"), ("pl2", "Sommer am Meer", "roh/109588.jpg"),
                   ("pl3", "Lange Autofahrt", None), ("pl4", "Konzentration", "fertig/pl-fokus.jpg")]


def dress(folder):
    def read(name):
        with open(os.path.join(folder, name), "rb") as f:
            return ("image/jpeg", f.read())
    for album, (title, name) in zip(ALBUMS, COVER_ALBUMS):
        COVERS[album["id"]] = read(f"fertig/{name}.jpg")
        album["name"] = title
        for song in album["songs"]:
            song["album"] = title
    BARE.add("al13")
    for i, artist in enumerate(ARTISTS_):
        COVERS[artist["id"]] = read(f"fertig/{COVER_ARTISTS[i % len(COVER_ARTISTS)]}.jpg")
    for k, (pid, title, name) in enumerate(COVER_PLAYLISTS):
        p = next(p for p in STATE["playlists"] if p["id"] == pid)
        # One song from each album, so the mosaic has four different covers.
        p.update(name=title, songs=[ALBUMS[(i + 3 * k) % 16]["songs"][i // 16]["id"] for i in range(24)], bare=name is None)
        if name:
            COVERS[pid] = read(name)


def fresh_state():
    return {
        "starred_albums": ["al2", "al5", "al9"], "starred_artists": ["ar1"], "starred_songs": ["s1-1", "s3-2"],
        "playlists": [
            {"id": "pl1", "name": "Morning Mix", "songs": [s["id"] for s in SONGS[0:8]]},
            {"id": "pl2", "name": "Late Night", "songs": [s["id"] for s in SONGS[20:30]]},
            {"id": "pl3", "name": "Road Trip", "songs": [s["id"] for s in SONGS[40:52]]},
            {"id": "pl4", "name": "Amazing", "songs": [s["id"] for s in SONGS[10:16]]},
        ],
        "next_pl": 5, "queue": None,
    }


STATE = fresh_state()
# What the server plays: ok | down (drops every request) | silent (a dead spot: takes every request and answers once the state changes) | empty (a library without music) | expired (refuses the sign-in)
# | heard (every song was played, so artists have Top-Songs) | refuses-hearts (every heart is refused, all else works)
# | odd-albums (the newest album has a very long name, the one before it no cover) | slow (lists take six seconds) | slow-songs (each song takes two seconds before it comes) | slow-artist (one artist's page takes four seconds)
# | slow-playlists (pl1 takes eight seconds, every other one twelve: chosen first, it is also there first) | slow-genre (the albums of a genre's page take five seconds).
# A test switches it with GET /fixture/mode?state=<one of them>.
MODE = {"state": "ok"}
# The end of every cover id, as Navidrome writes it: it changes with the picture, so an app may keep the picture by it.
PRINT = os.environ.get("FIXTURE_PRINT", "_374cf57867b98a5b")   # another one: no app shows a picture it kept from a run before
LOG = "FIXTURE_LOG" in os.environ  # one line per request: when, the mode, what was asked for, its id and range
EMPTY = {"getAlbumList2": "albumList2", "getArtists": "artists", "getPlaylists": "playlists", "getGenres": "genres",
         "getStarred2": "starred2", "search3": "searchResult3", "getRandomSongs": "randomSongs"}

# ---- the Jellyfin test server with pictures ------------------------------------------------------------------------------
# GET /fixture/jellyfin?tag=v1 passes everything on (a Subsonic call is not found) to the Jellyfin test server on this computer and gives
# every artist there a photo (tag `v1`) and a different backdrop; another tag is another photo, an empty one ends it. Nothing
# is written there: play reports, hearts and edits are answered here.
JELLYFIN = ("127.0.0.1", 47540)
PICTURES = {"tag": ""}
RELAYED_POSTS = re.compile(r"^/(Users/AuthenticateByName|Items/[^/]+/PlaybackInfo)$", re.I)


def with_pictures(node):
    """Every artist in a Jellyfin answer with the photo and the backdrop."""
    if isinstance(node, list):
        for one in node:
            with_pictures(one)
    elif isinstance(node, dict):
        if node.get("Type") == "MusicArtist":
            node["ImageTags"] = {"Primary": PICTURES["tag"]}
            node["BackdropImageTags"] = ["wide"]
        for one in node.values():
            with_pictures(one)
    return node


# ---- JSON shapes ---------------------------------------------------------------------------------------------------


def j_song(s, st):
    out = {"id": s["id"], "parent": s["albumId"], "isDir": False, "title": s["title"], "album": s["album"],
            "artist": s["artist"], "track": s["track"], "year": s["year"], "genre": s["genre"], "coverArt": "mf-" + s["albumId"] + PRINT,
            "size": s["duration"] * 44100, "contentType": "audio/wav", "suffix": "wav", "duration": s["duration"],
            "bitRate": 352, "path": f'{s["artist"]}/{s["album"]}/{s["track"]:02d} - {s["title"]}.wav',
            "playCount": 50 - s["track"] if MODE["state"] == "heard" else 0, "created": CREATED, "albumId": s["albumId"], "artistId": s["artistId"], "type": "music",
            **({"starred": CREATED} if s["id"] in st["starred_songs"] else {}),
            "mediaType": "song", "channelCount": 1, "samplingRate": 22050, "artists": [{"id": s["artistId"], "name": s["artist"]}],
            "displayArtist": s["artist"]}
    if bare(s["albumId"]):
        del out["coverArt"]
    return out


def bare(album):
    return album in BARE or MODE["state"] == "odd-albums" and album == "al15"


def j_album(a, st, with_songs=False):
    out = {"id": a["id"], "name": a["name"], "artist": a["artist"], "artistId": a["artistId"], "coverArt": "al-" + a["id"] + PRINT,
           "songCount": len(a["songs"]), "duration": a["duration"], "playCount": 100 - a["index"] * 3, "created": f"2026-01-{a['index'] + 1:02d}T00:00:00Z",
           "year": a["year"], "genre": a["genre"], "genres": [{"name": a["genre"]}], "isCompilation": False,
           "sortName": a["name"].lower(), "artists": [{"id": a["artistId"], "name": a["artist"]}], "displayArtist": a["artist"]}
    if MODE.get("albums"):
        out["releaseTypes"] = ["Album"]
    if MODE["state"] == "odd-albums" and a["id"] == "al16":
        out["name"] = out["sortName"] = LONG_NAME
    if bare(a["id"]):
        del out["coverArt"]
    if a["id"] in st["starred_albums"]:
        out["starred"] = CREATED
    if with_songs:
        out["song"] = [j_song(s, st) for s in a["songs"]]
    return out


def j_artist(a, st, with_albums=False):
    out = {"id": a["id"], "name": a["name"], "coverArt": "ar-" + a["id"] + PRINT, "albumCount": len(a["albums"]), "sortName": a["name"].lower(),
           "roles": ["artist", "albumartist"]}
    if a["id"] in st["starred_artists"]:
        out["starred"] = CREATED
    if with_albums:
        out["album"] = [j_album(x, st) for x in a["albums"]]
    return out


LYRICS = False
PLAIN = False
SAMPLE_LYRICS = {"lang": "de", "synced": True, "line": [{"start": i * 4000, "value": line} for i, line in enumerate((
    "Ein Licht geht durch das Zimmer", "und bleibt auf deiner Hand", "Der Morgen steht im Fenster", "wie damals unbekannt",
    "Wir zählen keine Stunden", "wir lassen alles stehn", "Und wer zuletzt gegangen ist", "der wird den Tag noch sehn",
    "Komm, mach die Türen offen", "das Meer ist nicht mehr weit"))]}



def sample_lyrics():
    """The same lines without their times (`--plain-lyrics`), three times over: a text to scroll."""
    if not PLAIN:
        return SAMPLE_LYRICS
    return {"lang": "de", "synced": False, "line": [{"value": line["value"]} for line in SAMPLE_LYRICS["line"] * 3]}


def j_playlist(p, st, with_songs=False):
    songs = [SONG_BY_ID[i] for i in p["songs"]]
    out = {"id": p["id"], "name": p["name"], "songCount": len(songs), "duration": sum(s["duration"] for s in songs),
           "owner": USER, "public": False, "created": CREATED, "changed": CREATED, "coverArt": "pl-" + p["id"] + PRINT}
    if p.get("bare"):
        del out["coverArt"]
    if with_songs:
        out["entry"] = [j_song(s, st) for s in songs]
    return out


def page(items, q):
    off = int(q.get("offset", ["0"])[0])
    size = int(q.get("size", ["10"])[0])
    return items[off:off + size]


def album_list(kind, q, st):
    albums = list(ALBUMS)
    if kind == "newest":
        albums = sorted(albums, key=lambda a: -a["index"])
    elif kind == "recent":
        albums = [ALBUMS[i] for i in (3, 0, 7, 1, 10, 5, 12, 2, 9, 14, 4, 11)]
    elif kind == "frequent":
        albums = sorted(albums, key=lambda a: (a["index"] * 5) % 16)
    elif kind == "random":
        albums = [ALBUMS[(i * 5 + 3) % len(ALBUMS)] for i in range(len(ALBUMS))]  # fixed "random" order
    elif kind == "starred":
        albums = [a for a in albums if a["id"] in st["starred_albums"]]
    elif kind == "alphabeticalByName":
        albums = sorted(albums, key=lambda a: a["name"].lower())
    elif kind == "alphabeticalByArtist":
        albums = sorted(albums, key=lambda a: (a["artist"], a["name"]))
    elif kind == "highest":
        albums = sorted(albums, key=lambda a: (-(a["index"] % 5), a["index"]))
    elif kind == "byYear":
        lo, hi = int(q.get("fromYear", ["0"])[0]), int(q.get("toYear", ["9999"])[0])
        albums = sorted([a for a in albums if min(lo, hi) <= a["year"] <= max(lo, hi)], key=lambda a: a["year"], reverse=lo > hi)
    elif kind == "byGenre":
        g = q.get("genre", [""])[0]
        albums = [a for a in albums if a["genre"] == g]
    return page(albums, q)


def search(q, st):
    needle = q.get("query", [""])[0].strip('"').lower()
    ar = [a for a in ARTISTS_ if needle in a["name"].lower()]
    al = [a for a in ALBUMS if needle in a["name"].lower() or needle in a["artist"].lower()]
    so = [s for s in SONGS if needle in s["title"].lower() or needle in s["artist"].lower() or needle in s["album"].lower()]

    def sl(items, key, default, offkey):
        off = int(q.get(offkey, ["0"])[0])
        n = int(q.get(key, [str(default)])[0])
        return items[off:off + n]
    return {"artist": [j_artist(a, st) for a in sl(ar, "artistCount", 20, "artistOffset")],
            "album": [j_album(a, st) for a in sl(al, "albumCount", 20, "albumOffset")],
            "song": [j_song(s, st) for s in sl(so, "songCount", 20, "songOffset")]}

# ---- request handling ------------------------------------------------------------------------------------------------


def envelope(payload=None, error=None):
    body = {"status": "failed" if error else "ok", "version": "1.16.1", "type": "navidrome", "serverVersion": "0.64.0 (fixture)", "openSubsonic": True}
    if error:
        body["error"] = {"code": error[0], "message": error[1]}
    if payload:
        body.update(payload)
    return {"subsonic-response": body}


def authed(q):
    if q.get("u", [""])[0] not in (USER, "gast"):   # "gast": a second account with the same songs
        return False
    if "t" in q and "s" in q:
        return hashlib.md5((PASSWORD + q["s"][0]).encode()).hexdigest() == q["t"][0]
    p = q.get("p", [""])[0]
    if p.startswith("enc:"):
        p = bytes.fromhex(p[4:]).decode()
    return p == PASSWORD


def handle(name, q):
    st = STATE
    if name == "ping":
        return {}
    if name == "getOpenSubsonicExtensions":
        return {"openSubsonicExtensions": [{"name": "songLyrics", "versions": [1]}]}
    if name == "getMusicFolders":
        return {"musicFolders": {"musicFolder": [{"id": 1, "name": "Fixture"}]}}
    if name in ("search3", "getAlbumList2"):
        MODE["deepest"] = max([MODE.get("deepest", 0)] + [int(q.get(k, ["0"])[0]) for k in ("offset", "albumOffset", "songOffset")])
    if name == "getAlbumList2":
        return {"albumList2": {"album": [j_album(a, st) for a in album_list(q.get("type", ["newest"])[0], q, st)]}}
    if name == "getAlbum":
        a = ALBUM_BY_ID.get(q.get("id", [""])[0])
        return {"album": j_album(a, st, True)} if a else ("err", 70, "not found")
    if name == "getArtists":
        by = {}
        for a in sorted(ARTISTS_, key=lambda a: a["name"]):
            by.setdefault(a["name"][0].upper(), []).append(j_artist(a, st))
        return {"artists": {"ignoredArticles": "", "index": [{"name": k, "artist": v} for k, v in sorted(by.items())]}}
    if name == "getArtist":
        a = ARTIST_BY_ID.get(q.get("id", [""])[0])
        return {"artist": j_artist(a, st, True)} if a else ("err", 70, "not found")
    if name == "getGenres":
        return {"genres": {"genre": [{"value": g, "songCount": sum(1 for s in SONGS if s["genre"] == g),
                                      "albumCount": sum(1 for a in ALBUMS if a["genre"] == g)} for g in GENRES]}}
    if name == "getPlaylists":
        return {"playlists": {"playlist": [j_playlist(p, st) for p in st["playlists"]]}}
    if name == "getPlaylist":
        p = next((p for p in st["playlists"] if p["id"] == q.get("id", [""])[0]), None)
        return {"playlist": j_playlist(p, st, True)} if p else ("err", 70, "not found")
    if name == "createPlaylist":
        pid = q.get("playlistId", [None])[0]
        ids = q.get("songId", [])
        if pid:
            p = next((p for p in st["playlists"] if p["id"] == pid), None)
            if not p:
                return ("err", 70, "not found")
            p["songs"] = ids
        else:
            p = {"id": f"pl{st['next_pl']}", "name": q.get("name", ["New"])[0], "songs": ids}
            st["next_pl"] += 1
            st["playlists"].append(p)
        return {"playlist": j_playlist(p, st, True)}
    if name == "updatePlaylist":
        p = next((p for p in st["playlists"] if p["id"] == q.get("playlistId", [""])[0]), None)
        if not p:
            return ("err", 70, "not found")
        if "name" in q:
            p["name"] = q["name"][0]
        for i in sorted((int(x) for x in q.get("songIndexToRemove", [])), reverse=True):
            if 0 <= i < len(p["songs"]):
                del p["songs"][i]
        p["songs"] += q.get("songIdToAdd", [])
        return {}
    if name == "deletePlaylist":
        st["playlists"] = [p for p in st["playlists"] if p["id"] != q.get("id", [""])[0]]
        return {}
    if name == "search3":
        return {"searchResult3": search(q, st)}
    if name == "getStarred2":
        return {"starred2": {"artist": [j_artist(ARTIST_BY_ID[i], st) for i in st["starred_artists"]],
                             "album": [j_album(ALBUM_BY_ID[i], st) for i in st["starred_albums"]],
                             "song": [j_song(SONG_BY_ID[i], st) for i in st["starred_songs"]]}}
    if name in ("star", "unstar"):
        on = name == "star"
        for key, lst in (("id", "starred_songs"), ("albumId", "starred_albums"), ("artistId", "starred_artists")):
            for i in q.get(key, []):
                if key == "id" and i in ALBUM_BY_ID:
                    lst = "starred_albums"
                if key == "id" and i in ARTIST_BY_ID:
                    lst = "starred_artists"
                cur = st[lst]
                if on and i not in cur:
                    cur.append(i)
                if not on and i in cur:
                    cur.remove(i)
        return {}
    if name == "getRandomSongs":
        songs = [s for s in SONGS if "genre" not in q or s["genre"] == q["genre"][0]]
        songs = [songs[(i * 7 + 1) % len(songs)] for i in range(len(songs))]  # fixed order
        return {"randomSongs": {"song": [j_song(s, st) for s in page(songs, {"size": q.get("size", q.get("count", ["50"]))})]}}
    if name == "getSongsByGenre":
        songs = [s for s in SONGS if s["genre"] == q.get("genre", [""])[0]]
        return {"songsByGenre": {"song": [j_song(s, st) for s in page(songs, {"size": q.get("count", ["10"]), "offset": q.get("offset", ["0"])})]}}
    if name in ("getSimilarSongs", "getSimilarSongs2"):
        return {"similarSongs2" if name.endswith("2") else "similarSongs": {"song": [j_song(s, st) for s in SONGS[:10]]}}
    if name == "getTopSongs":
        a = next((x for x in ARTISTS_ if x["name"] == q.get("artist", [""])[0]), None)
        songs = [s for al in a["albums"] for s in al["songs"]][:5] if a else []
        return {"topSongs": {"song": [j_song(s, st) for s in songs]}}
    if name in ("getArtistInfo2", "getArtistInfo"):
        return {"artistInfo2": {"biography": "", "similarArtist": []}}
    if name in ("getLyricsBySongId",):
        return {"lyricsList": {"structuredLyrics": [sample_lyrics()] if LYRICS else []}}
    if name == "getLyrics":
        return {"lyrics": {}}
    if name == "getPlayQueue":
        return {"playQueue": st["queue"]} if st["queue"] else {}
    if name == "savePlayQueue":
        st["queue"] = None
        return {}
    if name == "getNowPlaying":
        return {"nowPlaying": {}}
    if name in ("scrobble", "setRating"):
        return {}
    return ("err", 0, f"unsupported {name}")


# ---- media ---------------------------------------------------------------------------------------------------------------
_media_cache = {}


def wav_bytes(freq, seconds):
    key = (round(freq, 3), seconds)
    if key not in _media_cache:
        rate = 22050
        buf = io.BytesIO()
        with wave.open(buf, "wb") as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate)
            frames = bytearray()
            fade = rate // 20
            total = rate * seconds
            for n in range(total):
                env = min(1.0, n / fade, (total - n) / fade)
                frames += struct.pack("<h", int(6000 * env * math.sin(2 * math.pi * freq * n / rate)))
            w.writeframes(bytes(frames))
        _media_cache[key] = buf.getvalue()
    return _media_cache[key]


def png_bytes(seed, size):
    key = ("png", seed, size)
    if key not in _media_cache:
        h = int(hashlib.md5(seed.encode()).hexdigest()[:6], 16)
        hue = (h % 360) / 360.0
        rows = bytearray()
        for y in range(size):
            t = y / max(size - 1, 1)
            r, g, b = hsv(hue, 0.55, 0.95 - 0.5 * t)
            if abs(t - 0.5) < 0.06:
                r, g, b = hsv((hue + 0.5) % 1, 0.3, 1.0)
            rows += b"\x00" + bytes((r, g, b)) * size
        def chunk(tag, data):
            c = struct.pack(">I", len(data)) + tag + data
            return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        _media_cache[key] = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0))
                             + chunk(b"IDAT", zlib.compress(bytes(rows), 6)) + chunk(b"IEND", b""))
    return _media_cache[key]


def hsv(h, s, v):
    i = int(h * 6); f = h * 6 - i
    p, q_, t = v * (1 - s), v * (1 - f * s), v * (1 - (1 - f) * s)
    r, g, b = [(v, t, p), (q_, v, p), (p, v, t), (p, q_, v), (t, p, v), (v, p, q_)][i % 6]
    return int(r * 255), int(g * 255), int(b * 255)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def send(self, code, ctype, body, extra=None):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Accept-Ranges", "bytes")
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    do_HEAD = do_GET = do_POST = do_DELETE = lambda self: self.serve()
    body = b""

    def serve(self):
        url = urlparse(self.path)
        q = parse_qs(url.query)
        if self.command == "POST":
            self.body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
            if not PICTURES["tag"]:
                q.update(parse_qs(self.body.decode()))
        if url.path == "/fixture/mode":
            MODE["state"] = q.get("state", ["ok"])[0]
            return self.send(200, "text/plain", MODE["state"].encode())
        if url.path == "/fixture/deepest":  # the highest offset asked of a list of albums or songs since the last `grow`
            return self.send(200, "text/plain", str(MODE.get("deepest", 0)).encode())
        if url.path == "/fixture/grow":  # songs=N: the tests' own library and N songs more, 0 for none
            with STATE_LOCK:
                MODE["deepest"] = 0
                shrink()
                grow(int(q.get("songs", ["0"])[0]))
            return self.send(200, "text/plain", str(len(SONGS)).encode())
        if url.path == "/fixture/jellyfin":
            PICTURES["tag"] = q.get("tag", [""])[0]
            return self.send(200, "text/plain", PICTURES["tag"].encode())
        if PICTURES["tag"]:  # one kind of server at a time: the app takes an address that answers a Subsonic ping for Navidrome
            return self.send(404, "text/plain", b"not found") if url.path.startswith("/rest/") else self.relay(url, q)
        if LOG:
            print(f"{time.time():.2f} {MODE['state']} {url.path} {q.get('id', ['-'])[0]} {self.headers.get('Range') or 'all'}", flush=True)
        while MODE["state"] == "silent":
            time.sleep(0.2)
        if MODE["state"] == "down":
            self.close_connection = True
            return self.connection.close()
        m = re.match(r"^/rest/([A-Za-z0-9]+)(?:\.view)?$", url.path)
        if not m:
            return self.send(404, "text/plain", b"not found")
        name = m.group(1)
        if not authed(q) or MODE["state"] == "expired":
            return self.send(200, "application/json", json.dumps(envelope(error=(40, "Wrong username or password"))).encode())
        if MODE["state"] == "slow" and name.startswith(("search", "getAlbumList", "getArtists")):
            time.sleep(6)  # several one after the other, and the app gives up after 15
        if MODE["state"] == "slow-artist" and name == "getArtist":
            time.sleep(4)
        if MODE["state"] == "slow-playlists" and name == "getPlaylist":
            time.sleep(8 if q.get("id", [""])[0] == "pl1" else 12)
        if MODE["state"] == "slow-genre" and name == "getAlbumList2" and q.get("size", [""])[0] == "200":
            time.sleep(5)  # the page looks through the library in steps of 200
        if name == "stream" or name == "download":
            s = SONG_BY_ID.get(q.get("id", [""])[0])
            if not s:
                return self.send(404, "text/plain", b"no song")
            if MODE["state"] == "slow-songs":
                time.sleep(2)
            return self.ranged(wav_bytes(s["freq"], s["duration"]), "audio/wav")
        if name in ("getCoverArt", "getAvatar"):
            cid = q.get("id", ["none"])[0]
            seed = cid.removesuffix(PRINT).split("-", 1)[-1]
            seed = ALBUM_BY_ID[seed]["id"] if seed in ALBUM_BY_ID else seed
            if seed in COVERS:
                return self.send(200, *COVERS[seed])
            size = min(max(int(q.get("size", ["300"])[0]), 16), 600)
            return self.send(200, "image/png", png_bytes(seed, size))
        if name in ("star", "unstar") and MODE["state"] == "refuses-hearts":
            return self.send(200, "application/json", json.dumps(envelope(error=(50, "User is not authorized for the given operation"))).encode())
        with STATE_LOCK:
            result = {EMPTY[name]: {}} if MODE["state"] == "empty" and name in EMPTY else handle(name, q)
        if isinstance(result, tuple):
            body = envelope(error=(result[1], result[2]))
        else:
            body = envelope(result)
        self.send(200, "application/json", json.dumps(body).encode())

    def relay(self, url, q):
        picture = re.match(r"^/Items/[^/]+/Images/(Primary|Backdrop)", url.path)
        if picture and q.get("tag", [""])[0] in ("wide", "v1", "v2"):
            seed = "backdrop" if picture.group(1) == "Backdrop" else "photo-" + q["tag"][0]
            return self.send(200, "image/png", png_bytes(seed, 600))
        if self.command == "DELETE" or (self.command == "POST" and not RELAYED_POSTS.match(url.path)):
            return self.send(204, "text/plain", b"")
        there = http.client.HTTPConnection(*JELLYFIN, timeout=20)
        try:
            passed = {k: v for k, v in self.headers.items() if k.lower() not in ("host", "connection", "accept-encoding", "content-length")}
            there.request(self.command, self.path, self.body if self.command == "POST" else None, passed)
            answer = there.getresponse()
            data, ctype = answer.read(), answer.getheader("Content-Type", "application/octet-stream")
        except OSError:
            return self.send(502, "text/plain", b"no test server")
        finally:
            there.close()
        if "json" in ctype and data:
            data = json.dumps(with_pictures(json.loads(data))).encode().replace(b":%d" % JELLYFIN[1], b":%d" % self.server.server_port)
        extra = {"Content-Range": answer.getheader("Content-Range")} if answer.getheader("Content-Range") else None
        self.send(answer.status, ctype, data, extra)

    def ranged(self, data, ctype):
        rng = self.headers.get("Range")
        m = re.match(r"bytes=(\d*)-(\d*)", rng or "")
        if not m:
            return self.send(200, ctype, data)
        start = int(m.group(1)) if m.group(1) else max(len(data) - int(m.group(2)), 0)
        end = int(m.group(2)) if m.group(1) and m.group(2) else len(data) - 1
        end = min(end, len(data) - 1)
        self.send(206, ctype, data[start:end + 1], {"Content-Range": f"bytes {start}-{end}/{len(data)}"})


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=47533)
    ap.add_argument("--more-songs", type=int, default=0, help="a long library: this many songs more, ten to an album")
    ap.add_argument("--long", type=int, default=0, metavar="SECONDS", help="every song of the tests' own library lasts this long")
    ap.add_argument("--big-playlists", type=int, default=0, metavar="N", help="every playlist holds the first N songs")
    ap.add_argument("--plain-lyrics", action="store_true", help="with --lyrics: the lines come without times")
    ap.add_argument("--lyrics", action="store_true", help="every song has the same timed lines")
    ap.add_argument("--albums", action="store_true", help="every album says it is one; without it the short ones count as EPs and stay off Weiterhoeren")
    ap.add_argument("--covers", metavar="DIR", help="real sample covers from this folder instead of the painted ones")
    args = ap.parse_args()
    global LYRICS, PLAIN
    LYRICS = args.lyrics
    PLAIN = args.plain_lyrics
    MODE["albums"] = args.albums
    if args.long:
        for song in SONGS:
            song["duration"] = args.long
    grow(args.more_songs)
    if args.covers:
        dress(args.covers)
    # After the covers: dressing gives every playlist its own 24 songs.
    if args.big_playlists:
        for p in STATE["playlists"]:
            p["songs"] = [s["id"] for s in SONGS[:args.big_playlists]]
    srv = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    srv.daemon_threads = True
    print(f"music-fixture-server on 127.0.0.1:{args.port}", flush=True)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
