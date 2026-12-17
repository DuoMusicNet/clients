"""A real Rust node and an ephemeral HTTP listener. No Google account, device or SDK required."""
from pathlib import Path
import tempfile
import http.client
import json
import os
import secrets
import socket
import subprocess
from threading import Thread
import time
import unittest
from nodo_cast import Handler, Node, PrivateOutput, ThreadingHTTPServer

ORIGIN = "https://cast.example.test"
BINARY = os.getenv("RUST_CORE_BIN")


@unittest.skipUnless(BINARY,"Set RUST_CORE_BIN to test the private receiver")
class PrivateReceiver(unittest.TestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        base=Path(tmp.name)
        music=base/"music";music.mkdir()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1",0))
            port=sock.getsockname()[1]
        subprocess.run(["ffmpeg","-v","error","-nostdin","-f","lavfi","-i","anullsrc=r=44100:cl=stereo:d=8",
                        "-metadata","title=Viaje","-metadata","artist=Sol","-c:a","flac",str(music/"test.flac")],check=True)
        address=f"127.0.0.1:{port}"
        env=dict(PATH=os.environ["PATH"],DATA_DIR=str(base/"data"),MUSIC_DIR=str(music),CORE_LISTEN=address,
                 PUBLIC_URL="http://"+address,SCAN_INTERVAL_SECONDS="0")
        password=secrets.token_urlsafe(24)
        subprocess.run([BINARY,"user","add","tester","--password-stdin"],input=(password+"\n").encode(),
                       check=True,stdout=subprocess.DEVNULL,env=env)
        process=subprocess.Popen([BINARY],env=env,stderr=subprocess.DEVNULL,stdout=subprocess.DEVNULL)
        self.addCleanup(lambda: (process.terminate(),process.wait(timeout=10)))
        for _ in range(120):
            try:
                local=http.client.HTTPConnection("127.0.0.1",port,timeout=10)
                local.request("POST","/api/v1/auth/login",json.dumps(dict(username="tester",password=password,transport="bearer")),
                              {"Content-Type":"application/json"})
                result=json.loads(local.getresponse().read())
                local.close()
                break
            except OSError:
                time.sleep(.08)
        self.node=Node(port,result["session"]["token"])
        self.bridge=PrivateOutput(self.node,ORIGIN,"AAAAAAAA")
        self.addCleanup(self.bridge.close)
        self.s=ThreadingHTTPServer(("127.0.0.1",0),Handler)
        self.s.output=self.bridge
        Thread(target=self.s.serve_forever,daemon=True).start()
        self.addCleanup(lambda:(self.s.shutdown(),self.s.server_close()))

    def call(self,path,payload=None,cookie="",origin=ORIGIN,expected=200,extra=None):
        client=http.client.HTTPConnection("127.0.0.1",self.s.server_port,timeout=15)
        headers={"Host":self.bridge.host,"Origin":origin,"Cookie":cookie,"Content-Type":"application/json"}
        if extra:headers.update(extra)
        client.request("GET" if payload is None else "POST",path,None if payload is None else json.dumps(payload),headers)
        reply=client.getresponse()
        data=reply.read()
        client.close()
        self.assertEqual(reply.status,expected)
        self.assertNotIn(self.node.token.encode(),data)
        auth=reply.getheader("Set-Cookie","")
        if auth:
            self.assertIn("HttpOnly",auth)
            self.assertIn("Secure",auth)
        if reply.getheader("Content-Type","").startswith("application/json"):data=json.loads(data)
        return data,auth.split(";")[0]

    def test_scoped_track_and_lease(self):
        code={"pin":self.bridge.pin}
        self.call("/pair",code,origin="https://other.example.test",expected=403)
        _,sender=self.call("/pair",code)
        self.call("/pair",code,expected=403)
        self.call("/sender/search",{"q":"Viaje"},expected=403)
        items,_=self.call("/sender/search",{"q":"Viaje"},sender)
        self.assertEqual(items["items"][0]["title"],"Viaje")
        first=items["items"][0]["id"]
        selection,_=self.call("/sender/prepare",{"id":first},sender)
        challenge={"ticket":selection["ticket"]}
        active,player=self.call("/receiver/claim",challenge)
        self.call("/receiver/claim",challenge,expected=403)
        item=active["item"]
        self.call("/sender/search",{"q":"Viaje"},player,expected=403)
        path="/receiver/media/"+item
        self.call(path,cookie=sender,expected=403)
        self.call("/receiver/media/"+"f"*24,cookie=player,expected=403)
        data,_=self.call(path,cookie=player)
        self.assertGreater(len(data),1000)
        head,_=self.call(path,cookie=player,expected=206,extra={"Range":"bytes=0-63"})
        self.assertEqual(bytes(data[:64]),bytes(head))
        self.call("/receiver/report",dict(item=item,playing=True,position=1),player)
        for _ in range(40):
            active=self.node.request("playback/sessions")["items"]
            if active:break
            time.sleep(.05)
        self.assertTrue(active)
        self.assertEqual(active[0]["track"]["title"],"Viaje")
        self.assertEqual(active[0]["device"],"DuoMusic Cast")
        self.call("/receiver/report",dict(item=item,stop=True,position=2),player)
        self.call(path,cookie=player,expected=403)

if __name__=="__main__":
    unittest.main()
