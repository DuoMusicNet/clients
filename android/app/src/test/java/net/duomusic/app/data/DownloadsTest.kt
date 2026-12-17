package net.duomusic.app.data

import org.junit.Assert.*
import org.junit.Test
import java.nio.file.Files

class DownloadsTest {
    @Test fun onlyNewTracksAndInterruptedBackgroundTransfersResume(){
        val tracks=listOf("new","removed","paused","retry","ready").map{Track(id="local:"+it,title=it)}
        val list=OfflinePlaylist("pl","Lista","original",tracks.drop(1).map{it.id},0L)
        val copies=mapOf(
            tracks[2].id to DownloadItem(tracks[2],"original",CopyState.Paused),
            tracks[3].id to DownloadItem(tracks[3],"original",CopyState.Paused,automatic=true),
            tracks[4].id to DownloadItem(tracks[4],"original",CopyState.Ready)
        )
        assertEquals(listOf(tracks[0],tracks[3]),automaticTracks(list,tracks+tracks,copies))
        val profile="https://casa.test|elena|sources"
        val key=PlaylistSyncWorker.scopeKey(profile)
        assertEquals(64,key.length)
        assertFalse(key.contains("elena"))
        assertNotEquals(key,PlaylistSyncWorker.scopeKey(profile+"-updated"))
    }
    @Test fun onlyAvailableSourcesAdvertisingDownloadsAreOffered(){
        val sources = json.decodeFromString(Sources.serializer(),"""{"items":{
            "discos":{"id":"discos","name":"Discos","available":true,"capabilities":{"download":true,"audio":true}},
            "radio":{"id":"radio","name":"Radio","available":true,"capabilities":{"audio":true}},
            "red":{"id":"red","name":"Red","available":false,"capabilities":{"download":true}},
            "otro":{"id":"otro","name":"Otro","available":true}
        }}""")
        assertEquals(setOf("discos"),sources.downloadable)
    }
    @Test fun onlyThePausedQueueFollowsTheSameMembershipAcrossOrigins() {
        val local=ServerProfile(origin="https://casa.test",serverId="a",online=true,
            issuer="https://accounts.test",queueScope="0".repeat(64),standalone=true)
        val gateway=local.copy(origin="https://relay.test",relayed=true)
        assertEquals(local.playbackKey("alex"),gateway.playbackKey("alex"))
        assertNotEquals(local.key("alex"),gateway.key("alex"))
        assertNotEquals(local.playbackKey("alex"),gateway.playbackKey("pablo"))
        assertNotEquals(local.playbackKey("alex"),gateway.playbackKey("alex",listOf("private")))
    }
    @Test fun storedContentIsScopedAndPartialFilesNeverPlay() {
        val temp = Files.createTempDirectory("download-test").toFile()
        try {
            val files = DownloadFiles(temp,"casa|maria")
            val track = Track(id="local:xyz", title="Tema")
            val item = DownloadItem(track,"original",CopyState.Ready,bytes=4)
            files.save(item)
            assertEquals(CopyState.Error,files.load()[track.id]?.state)
            files.part(track.id).writeBytes(byteArrayOf(1,2))
            files.save(item.copy(state=CopyState.Running,bytes=2,expected=4,validator="\"v1\""))
            assertEquals(CopyState.Paused,files.load()[track.id]?.state)
            files.part(track.id).appendBytes(byteArrayOf(3,4))
            DownloadFiles.move(files.part(track.id), files.audio(track.id))
            files.save(item)
            assertEquals(item, files.load()[track.id])
            assertTrue(DownloadFiles(temp,"casa|pablo").load().isEmpty())
            assertTrue(DownloadFiles(temp,"estudio|maria").load().isEmpty())
            assertFalse(files.audio("../../abc").name.contains('/'))
            files.delete(track.id)
            assertTrue(files.load().isEmpty())
            assertFalse(files.audio(track.id).exists())
        } finally { temp.deleteRecursively() }
    }

    @Test fun resumeRequiresAContiguousRangeWithMatchingLength(){
        assertEquals(123L,DownloadFiles.completeRange("bytes 50-122/123",50,123))
        for (invalid in listOf(null,"bytes 51-122/123","bytes 50-120/123","bytes 50-123/124","bytes 50-122/*")){
            assertNull(DownloadFiles.completeRange(invalid,50,123))
        }
    }
}
