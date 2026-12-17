'use strict'
const receiver=cast.framework.CastReceiverContext.getInstance()
const player=receiver.getPlayerManager()
let active='',timer=0,generation=0,ack=null
async function post(path,body) {
  const result=await fetch('/receiver/'+path,{method:'POST',headers:{'Content-Type':'application/json'},
    credentials:'same-origin',redirect:'error',cache:'no-store',body:JSON.stringify(body),keepalive:!!body.stop})
  if(!result.ok)throw Error('Not authorized')
  return result.json()
}
async function pulse(stop=false){
  const item=active
  if(!item)return
  const position=player.getCurrentTimeSec()
  const state=player.getPlayerState()
  if(stop){active='';clearInterval(timer)}
  try{
    const reply=await post('report',{item,ack,position:Number.isFinite(position)?Math.max(position,0):0,
      playing:state==='PLAYING',buffering:state==='BUFFERING',stop})
    if(item!==active)return
    ack=null
    if(reply.command){
      const command=reply.command
      if(command.action==='pause')player.pause()
      else if(command.action==='play')player.play()
      else if(command.action==='seek'&&Number.isFinite(command.position))player.seek(command.position)
      ack=command.id
      setTimeout(()=>void pulse(),200)
    }
  }catch{
    if(item===active){
      active='';clearInterval(timer)
      player.stop()
    }
  }
}
player.setMessageInterceptor(cast.framework.messages.MessageType.LOAD,async request=>{
  const ticket=request.customData?.ticket
  if(!/^[a-zA-Z0-9_-]{43}$/.test(ticket||''))return null
  const mine=++generation
  try{
    await pulse(true)
    const result=await post('claim',{ticket})
    if(mine!==generation||!/^[a-f0-9]{24}$/.test(result.item))return null
    active=result.item;ack=null
    const url=location.origin+'/receiver/media/'+active
    // Rebuild using a local URL. An incoming sender cannot select a remote media URL.
    const media=new cast.framework.messages.MediaInformation()
    media.contentId=url;media.contentUrl=url;media.contentType='audio/mpeg'
    media.streamType=cast.framework.messages.StreamType.BUFFERED
    const metadata=new cast.framework.messages.MusicTrackMediaMetadata()
    metadata.title=String(request.media?.metadata?.title||'DuoMusic').slice(0,200)
    metadata.artist=String(request.media?.metadata?.artist||'').slice(0,160)
    media.metadata=metadata
    request.media=media;request.customData=null;request.queueData=null
    request.credentials=null;request.autoplay=true
    clearInterval(timer);timer=setInterval(()=>void pulse(),2200)
    return request
  }catch{return null}
})
player.addEventListener(cast.framework.events.EventType.MEDIA_FINISHED,()=>void pulse(true))
window.addEventListener('pagehide',()=>void pulse(true))
receiver.start()
