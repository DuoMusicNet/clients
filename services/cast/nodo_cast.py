#!/usr/bin/env python3
"""Opt-in Google Cast laboratory for one test account. Runs on the music node."""
import argparse
import http.client
from http.cookies import SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import math
import os
from pathlib import Path
import re
import secrets
from threading import RLock, Thread
from websockets.sync.client import connect
from websockets.exceptions import WebSocketException
import time
from urllib.parse import quote, urlsplit

ROOT = Path(__file__).resolve().parent
FILES = {"/":"sender.html","/sender.js":"sender.js","/receiver.html":"receiver.html",
         "/receiver.js":"receiver.js","/style.css":"style.css"}


def require(ok):
    if not ok:
        raise ValueError("Request denied")


def fresh():
    return secrets.token_urlsafe(32)


class Node:
    def __init__(self, port, token):
        require(0 < port < 65536 and token and token.isascii())
        self.port = port
        self.token = token

    def request(self, route, body=None, headers=None, stream=False):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        keep = False
        try:
            hdr = {"Authorization":"Bearer "+self.token, "Content-Type":"application/json"}
            if headers:
                hdr.update(headers)
            conn.request("GET" if body is None else "POST", "/api/v1/"+route,
                         None if body is None else json.dumps(body).encode(), hdr)
            res = conn.getresponse()
            if res.status==409:
                raise RuntimeError("Output conflict")
            require(res.status in (200,206))
            if stream:
                keep = True
                return conn,res
            raw=res.read(4194305)
            require(len(raw)<=4194304)
            return json.loads(raw)
        finally:
            if not keep:
                conn.close()


class PrivateOutput:
    def __init__(self,node,origin,app_id):
        url=urlsplit(origin)
        require(re.fullmatch(r"[a-z0-9][a-z0-9.-]+(?::\d+)?",url.netloc) and origin=="https://"+url.netloc)
        require(re.fullmatch("[0-9A-F]{8}",app_id))
        self.node,self.origin,self.host,self.app_id=node,origin,url.netloc,app_id
        self.device=secrets.token_hex(16)
        self.lock=RLock()
        self.pin=secrets.token_hex(12)
        self.until=time.monotonic()+300
        self.sender=None
        self.pending=None
        self.active=None
        self.ws=None
        self.command=None

    def close(self):
        with self.lock:
            ws=self.ws
            self.ws=None
            self.active=None
            self.command=None
        if ws:ws.close()

    def connect(self):
        if self.ws:return
        ws=connect(f"ws://127.0.0.1:{self.node.port}/api/v1/connect",proxy=None,
            additional_headers={"Authorization":"Bearer "+self.node.token},open_timeout=6,close_timeout=2)
        ws.send(json.dumps(dict(type="hello",version=1,platform="web",name="DuoMusic Cast",
                   role="player",deviceKey=self.device,capabilities=["output"])))
        if json.loads(ws.recv(timeout=5)).get("type")!="ready":
            ws.close()
            raise ValueError("Connect unavailable")
        self.ws=ws
        Thread(target=self.watch,args=(ws,),daemon=True).start()

    def watch(self,ws):
        try:
            for text in ws:
                event=json.loads(text)
                with self.lock:
                    if ws is not self.ws:return
                    if event.get("type")=="playbackLost":
                        self.active=None
                        self.command=None
                    if event.get("type")=="command":
                        track=self.active
                        if (track and event.get("trackId")==track["id"] and not self.command
                                and event.get("action") in ("pause","play","seek")):
                            self.command=event
                        else:
                            ws.send(json.dumps(dict(type="ack",id=event["id"],ok=False,error="UNSUPPORTED")))
        except (ValueError,WebSocketException,OSError):
            pass
        finally:
            with self.lock:
                if self.ws is ws:
                    self.active=None
                    self.ws=None
                    self.command=None

    def control(self,track,action):
        return self.node.request("playback/output",dict(deviceId=self.device,trackId=track["id"],
            turn=track.get("turn"),action=action,position=track.get("position",0)))

    def account(self):
        require(self.node.request("auth/me").get("access",{}).get("connect",True))

    def pair(self,pin):
        with self.lock:
            require(self.pin and time.monotonic()<self.until and secrets.compare_digest(pin,self.pin))
            self.account()
            self.pin=None
            self.sender=fresh()
            self.until=time.monotonic()+3600
            return self.sender

    def songs(self,query):
        self.account()
        require(isinstance(query,str) and 0<len(query.strip())<=100)
        items=self.node.request("catalog/search?q="+quote(query,safe="")+"&source=all&limit=30")
        return {"items":[{k:row.get(k,"") for k in ("id","title","artist")} for row in items["tracks"][:30]]}

    def prepare(self,track_id):
        self.account()
        require(re.fullmatch(r"[a-z][a-z0-9_-]{0,31}:[a-zA-Z0-9_-]{1,128}",track_id))
        safe=quote(track_id,safe="")
        t=self.node.request("catalog/tracks/"+safe)
        require(t["id"]==track_id)
        now={k:t.get(k,"") for k in ("id","title","artist","album")}
        now["duration"]=float(t.get("duration") or 0)
        require(math.isfinite(now["duration"]) and 0<=now["duration"]<=86400)
        with self.lock:
            ticket=fresh()
            self.pending=(ticket,time.monotonic()+45,now)
            return {"ticket":ticket,"title":now["title"],"artist":now["artist"]}

    def claim(self,ticket):
        with self.lock:
            require(self.pending and self.pending[1]>time.monotonic() and secrets.compare_digest(ticket,self.pending[0]))
            now=self.pending[2]
            self.pending=None
            self.account()
            self.node.request("playback",{"trackId":now["id"],"quality":"192","format":"mp3"})
            self.connect()
            self.command=None
            reply=self.control(now,"claim")
            now.update(turn=reply["turn"],bearer=fresh(),item=secrets.token_hex(12),
                       expiry=time.monotonic()+30,position=0)
            self.active=now
            return now["bearer"],now["item"]

    def current(self,value,item):
        with self.lock:
            t=self.active
            require(t and t["item"]==item and t["expiry"]>time.monotonic() and secrets.compare_digest(value,t["bearer"]))
            return t

    def media(self,key,item,byte_range):
        t=self.current(key,item)
        hdr={}
        if byte_range:
            require(re.fullmatch(r"bytes=\d{0,14}-\d{0,14}",byte_range))
            hdr["Range"]=byte_range
        return self.node.request("audio/"+quote(t["id"],safe="")+"?quality=192&format=mp3&output="+self.device,
                                 headers=hdr,stream=True)

    def report(self,key,body):
        with self.lock:
            t=self.current(key,body["item"])
            t["position"]=float(body.get("position",0))
            require(math.isfinite(t["position"]) and 0<=t["position"]<=86400)
            stopped=bool(body.get("stop"))
            self.control(t,"release" if stopped else "pulse")
            if stopped:self.active=None
            else:t["expiry"]=time.monotonic()+30
            # Only bounded, catalog-confirmed metadata is sent to the normal player API.
            state={"track":{k:t[k] for k in ("id","title","artist","album","duration")},"position":t["position"],
                   "duration":t["duration"],"playing":body.get("playing") is True,"buffering":body.get("buffering") is True}
            require(self.ws)
            self.ws.send(json.dumps({"type":"state","state":None if stopped else state}))
            if self.command:
                pending=self.command
                if body.get("ack")==pending["id"]:
                    self.ws.send(json.dumps({"type":"ack","id":pending["id"],"ok":True}))
                    self.command=None
                elif stopped or pending.get("expiresAt",0)<int(time.time()*1000):
                    self.command=None
                else:
                    return {"ok":True,"command":{k:pending.get(k) for k in ("id","action","position")}}
            return {"ok":True}


class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):
        pass

    def cookie(self,key):
        jar=SimpleCookie(self.headers.get("Cookie",""))
        return jar[key].value if key in jar else ""

    def reply(self,value,status=200,session=None,mime="application/json"):
        raw=value if isinstance(value,bytes) else json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type",mime)
        self.send_header("Content-Length",str(len(raw)))
        self.send_header("Cache-Control","private, no-store")
        self.send_header("Referrer-Policy","no-referrer")
        self.send_header("X-Content-Type-Options","nosniff")
        self.send_header("X-Frame-Options","DENY")
        if session:
            name,token,path,seconds=session
            self.send_header("Set-Cookie",f"{name}={token}; Path={path}; Secure; HttpOnly; SameSite=Strict; Max-Age={seconds}")
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        output=self.server.output
        if self.headers.get("Host")!=output.host:return self.reply({},403)
        if self.path in FILES:
            file=ROOT/FILES[self.path]
            mime={".html":"text/html; charset=utf-8",".js":"text/javascript",".css":"text/css"}[file.suffix]
            return self.reply(file.read_bytes(),mime=mime)
        if self.path=="/app.json":return self.reply({"id":output.app_id})
        match=re.fullmatch(r"/receiver/media/([0-9a-f]{24})",self.path)
        if not match:return self.reply({},404)
        key=self.cookie("duo_receiver")
        try:
            conn,res=output.media(key,match[1],self.headers.get("Range"))
        except (ValueError,OSError,RuntimeError,http.client.HTTPException):
            return self.reply({},403)
        try:
            self.send_response(res.status)
            for k in ("Content-Range","Content-Type","Content-Length","Accept-Ranges"):
                if res.getheader(k):self.send_header(k,res.getheader(k))
            self.send_header("Cache-Control","private, no-store")
            self.end_headers()
            while chunk:=res.read(65536):
                output.current(key,match[1])
                self.wfile.write(chunk)
        except (ValueError,OSError,http.client.HTTPException):
            self.close_connection=True
        finally:
            conn.close()

    def do_POST(self):
        out=self.server.output
        try:
            require(self.headers.get("Host")==out.host and self.headers.get("Origin")==out.origin)
            require(self.headers.get_content_type()=="application/json")
            length=int(self.headers.get("Content-Length","-1"))
            require(0<length<=2048)
            data=json.loads(self.rfile.read(length))
            if self.path=="/pair":
                token=out.pair(data["pin"])
                return self.reply({"paired":True},session=("duo_test",token,"/sender/",3600))
            if self.path=="/receiver/claim":
                token,item=out.claim(data["ticket"])
                return self.reply({"item":item},session=("duo_receiver",token,"/receiver/",3600))
            if self.path=="/receiver/report":
                return self.reply(out.report(self.cookie("duo_receiver"),data))
            require(out.sender and time.monotonic()<out.until and secrets.compare_digest(out.sender,self.cookie("duo_test")))
            if self.path=="/sender/search":return self.reply(out.songs(data["q"]))
            if self.path=="/sender/prepare":return self.reply(out.prepare(data["id"]))
            self.reply({},404)
        except RuntimeError:
            self.reply({"error":"output"},409)
        except (OSError,ValueError,TypeError,KeyError,AttributeError,http.client.HTTPException,WebSocketException):
            self.reply({},403)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--origin",required=True)
    parser.add_argument("--app-id",required=True)
    parser.add_argument("--port",default=8338,type=int)
    parser.add_argument("--node-port",default=3000,type=int)
    args=parser.parse_args()
    if not os.isatty(1):
        parser.exit(1,"Usa una terminal privada para obtener el código.\n")
    node=Node(args.node_port,os.environ.get("DUOMUSIC_MUSIC_TOKEN",""))
    output=PrivateOutput(node,args.origin,args.app_id)
    output.account()
    with ThreadingHTTPServer(("127.0.0.1",args.port),Handler) as server:
        server.output=output
        print("Abre",args.origin,"y vincula la prueba en cinco minutos.")
        print(output.pin)
        try:server.serve_forever()
        except KeyboardInterrupt:pass
        finally:output.close()

if __name__=="__main__":
    main()
