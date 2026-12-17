#!/usr/bin/env python3
"""Private Last.fm / ListenBrainz bridge. Dry run by default, never imports audio."""
import argparse
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import sqlite3
import time
from urllib.parse import urlencode, urlsplit
from uuid import UUID

SERVICES = ("lastfm", "listenbrainz")
MAX_BYTES = 90 * 1024 * 1024


def required(name):
    value = os.getenv(name, "")
    if not value or not value.isascii() or not value.isprintable() or value != value.strip():
        raise ValueError(f"Falta la variable {name}.")
    return value


def fetch(host, path, headers, body=None, limit=65536):
    # Redirects are deliberately unsupported, including on the music node.
    connection = http.client.HTTPSConnection(host, timeout=15)
    try:
        connection.request("POST" if body is not None else "GET", path, body=body, headers=headers)
        response = connection.getresponse()
        if response.status != 200:
            raise RuntimeError(f"Petición rechazada (HTTP {response.status}).")
        payload = response.read(limit + 1)
        if len(payload) > limit:
            raise ValueError("Respuesta demasiado grande.")
        return json.loads(payload)
    finally:
        connection.close()


def load(source, node, source_request=fetch):
    if source:
        if source.stat().st_size > MAX_BYTES:
            raise ValueError("El archivo supera el límite.")
        data = json.loads(source.read_bytes())
        if data.get("format") != "duomusic.listens.v1" or not isinstance(data.get("items"), list):
            raise ValueError("Formato de exportación desconocido.")
        return data["items"]
    url = urlsplit(node)
    if (url.scheme != "https" or not url.hostname or url.username or url.password or
            url.path not in ("", "/") or url.query or url.fragment or "@" in url.netloc):
        raise ValueError("Indica el origen HTTPS del nodo sin usuario ni ruta.")
    token = required("DUOMUSIC_MUSIC_TOKEN")
    result, cursor = [], ""
    for _ in range(100):
        query = urlencode({"limit": 500, **({"cursor": cursor} if cursor else {})})
        data = source_request(url.netloc, "/api/v1/library/listening/events?"+query,
                              {"Authorization":"Bearer "+token}, limit=4 * 1024 * 1024)
        if not isinstance(data["items"], list) or len(data["items"]) > 500:
            raise ValueError("Página de historial inesperada.")
        result.extend(data["items"])
        cursor = data.get("cursor")
        if not cursor:
            return result
    raise ValueError("Se ha superado el límite de páginas.")


def clean(text):
    if not isinstance(text, str) or not text.isprintable():
        return ""
    return text.strip()[:300]


def eligible(rows, now):
    if len(rows) > 50000:
        raise ValueError("Demasiadas entradas.")
    unique = {}
    for entry in rows:
        try:
            event = str(UUID(entry["eventId"]))
            started = int(entry["startedAt"]) // 1000
            duration = float(entry["duration"])
            elapsed = float(entry["playedMs"]) / 1000
            if (not math.isfinite(elapsed) or not 30 < duration <= 86400 or
                    elapsed < min(duration/2,240) or not 0 < started <= now):
                continue
            title, artist = clean(entry["title"]), clean(entry["artist"])
            if not title or not artist:
                continue
            unique[event] = dict(event=event, timestamp=started, artist=artist, title=title,
                                 album=clean(entry.get("album")), duration=round(duration))
        except (KeyError, TypeError, ValueError, OverflowError):
            continue
    return sorted(unique.values(), key=lambda row: row["timestamp"])


def listenbrainz(track, request):
    metadata = dict(artist_name=track["artist"], track_name=track["title"],
                    additional_info=dict(duration=track["duration"], submission_client="DuoMusic",
                                         submission_client_version="1.11.0"))
    if track["album"]:
        metadata["release_name"] = track["album"]
    payload = dict(listen_type="single", payload=[dict(listened_at=track["timestamp"],track_metadata=metadata)])
    result = request("api.listenbrainz.org", "/1/submit-listens",
                     {"Authorization": "Token "+required("LISTENBRAINZ_TOKEN"), "Content-Type":"application/json"},
                     json.dumps(payload,ensure_ascii=False).encode())
    if result.get("status") != "ok":
        raise RuntimeError("ListenBrainz no confirmó la escucha.")


def lastfm(track, request):
    values = {"method":"track.scrobble", "api_key":required("LASTFM_API_KEY"), "sk":required("LASTFM_SESSION"),
              "track[0]":track["title"], "artist[0]":track["artist"], "timestamp[0]":str(track["timestamp"]),
              "duration[0]":str(track["duration"])}
    if track["album"]:
        values["album[0]"] = track["album"]
    # This digest is the signature format defined by the Last.fm API.
    data = "".join(k + values[k] for k in sorted(values)) + required("LASTFM_SECRET")
    values["api_sig"] = hashlib.md5(data.encode("utf-8"),usedforsecurity=False).hexdigest()
    values["format"] = "json"
    result = request("ws.audioscrobbler.com", "/2.0/",
                     {"Content-Type":"application/x-www-form-urlencoded"}, urlencode(values).encode())
    if str(result.get("scrobbles",{}).get("@attr",{}).get("accepted")) != "1":
        raise RuntimeError("Last.fm no aceptó la escucha.")


def process(rows, services, state, send=False, request=fetch, limit=50, wait=time.sleep):
    counts = {}
    with sqlite3.connect(state,timeout=4) as db:
        db.execute("CREATE TABLE IF NOT EXISTS sent(provider TEXT,id TEXT,PRIMARY KEY(provider,id))")
        for provider in services:
            done = {r[0] for r in db.execute("SELECT id FROM sent WHERE provider=?", (provider,))}
            chosen = [t for t in rows if t["event"] not in done][:limit]
            counts[provider] = len(chosen)
            if not send:
                continue
            for t in chosen:
                db.execute("BEGIN IMMEDIATE")
                if db.execute("INSERT OR IGNORE INTO sent VALUES(?,?)",(provider,t["event"])).rowcount:
                    (listenbrainz if provider=="listenbrainz" else lastfm)(t,request)
                db.commit()
                wait(.5)
    return counts


def main():
    parser = argparse.ArgumentParser(description="Prueba privada de las escuchas de una sola cuenta de DuoMusic")
    origin = parser.add_mutually_exclusive_group(required=True)
    origin.add_argument("--archivo",type=Path)
    origin.add_argument("--nodo",help="Origen HTTPS de tu servidor de música")
    parser.add_argument("--servicio",choices=SERVICES,action="append",required=True)
    parser.add_argument("--enviar",action="store_true",help="Envía los metadatos de las escuchas elegidas al proveedor.")
    parser.add_argument("--limite",type=int,choices=range(1,51),default=50,metavar="1-50")
    parser.add_argument("--estado",type=Path,default=Path.home()/".duomusic"/"escuchas.sqlite")
    args = parser.parse_args()
    os.umask(0o077)
    args.estado.parent.mkdir(parents=True,exist_ok=True,mode=0o700)
    try:
        items = eligible(load(args.archivo,args.nodo), int(time.time()))
        for service,count in process(items,tuple(dict.fromkeys(args.servicio)),args.estado,args.enviar,limit=args.limite).items():
            print(service,count,"enviadas" if args.enviar else "pendientes, sin enviar")
    except (OSError,ValueError,TypeError,KeyError,AttributeError,RuntimeError,sqlite3.Error,http.client.HTTPException):
        parser.exit(1,"No se pudo completar la operación. Revisa la exportación, los permisos y las credenciales locales.\n")


if __name__=="__main__":
    main()
