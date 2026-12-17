from pathlib import Path
import tempfile
import json
import os
import unittest
from unittest.mock import patch
from urllib.parse import parse_qs
from uuid import uuid4
import escuchas as app


class Scrobbles(unittest.TestCase):
    def setUp(self):
        item=dict(eventId=str(uuid4()),artist="Álvaro",title="Sol",album="Día",startedAt=800000,
                  duration=300,playedMs=150000,user="private",url="private")
        self.base=item
        self.rows=app.eligible([item,dict(item,playedMs=0,eventId=str(uuid4())),item],1000)
        self.assertEqual(len(self.rows),1)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path=Path(tmp.name)/"test.db"

    def test_seek_short_progress_and_duplicates(self):
        def count(duration,seconds):
            return len(app.eligible([dict(self.base,duration=duration,playedMs=seconds*1000)],1000))
        self.assertEqual(count(30,30),0)
        self.assertEqual(count(900,239),0)
        self.assertEqual(count(900,240),1)
        self.assertEqual(count(150,75),1)
        self.assertEqual(count(151,75),0)
        self.assertEqual(count(300,float("nan")),0)

    @patch.dict(os.environ,{"LASTFM_SECRET":"test","LASTFM_API_KEY":"test","LASTFM_SESSION":"test",
                            "LISTENBRAINZ_TOKEN":"test","DUOMUSIC_MUSIC_TOKEN":"local-test-only"})
    def test_private_export_and_provider_payloads(self):
        sent=[]
        def record(host,path,headers,body):
            self.assertNotIn(b"private",body)
            self.assertNotIn(b"local-test-only",body)
            self.assertNotIn(self.base["eventId"].encode(),body)
            sent.append(host)
            if host=="api.listenbrainz.org":
                self.assertEqual(headers["Authorization"],"Token test")
                self.assertEqual(json.loads(body)["payload"][0]["track_metadata"]["artist_name"],"Álvaro")
                return {"status":"ok"}
            self.assertEqual(host,"ws.audioscrobbler.com")
            fields=parse_qs(body.decode())
            self.assertEqual(fields["timestamp[0]"],["800"])
            self.assertEqual(fields["artist[0]"],["Álvaro"])
            self.assertEqual(len(fields["api_sig"][0]),32)
            return {"scrobbles":{"@attr":{"accepted":"1"}}}
        app.process(self.rows,app.SERVICES,self.path,request=record)
        self.assertEqual(sent,[])
        for _ in range(2):
            app.process(self.rows,app.SERVICES,self.path,True,record,wait=lambda _:None)
        self.assertEqual(sorted(sent),["api.listenbrainz.org","ws.audioscrobbler.com"])
        self.assertNotIn("Álvaro".encode(),self.path.read_bytes())

    @patch.dict(os.environ,{"LISTENBRAINZ_TOKEN":"test","DUOMUSIC_MUSIC_TOKEN":"local-test-only"})
    def test_failure_remains_pending_and_node_credentials_are_scoped(self):
        with self.assertRaises(RuntimeError):
            app.process(self.rows,["listenbrainz"],self.path,True,lambda *a:{"status":"error"})
        self.assertEqual(app.process(self.rows,["listenbrainz"],self.path),{"listenbrainz":1})
        def node(host,path,headers,limit):
            self.assertEqual(host,"music.example.test:32443")
            self.assertEqual(headers,{"Authorization":"Bearer local-test-only"})
            self.assertTrue(path.startswith("/api/v1/library/listening/events?"))
            return {"items":[self.base],"cursor":None}
        self.assertEqual(app.load(None,"https://music.example.test:32443",node),[self.base])
        for url in ["http://invalid.test","https://me@invalid.test","https://invalid.test/audio"]:
            with self.assertRaises(ValueError):app.load(None,url,node)

if __name__=="__main__":
    unittest.main()
