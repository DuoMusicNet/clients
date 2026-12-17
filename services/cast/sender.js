'use strict'
const byId=id=>document.getElementById(id)
const statusText=message=>{byId('status').textContent=message}
const failed=()=>statusText('No se pudo completar la prueba. Revisa el receptor, la cuenta y la salida activa.')
async function post(path,body) {
  const res=await fetch(path,{method:'POST',headers:{'Content-Type':'application/json'},cache:'no-store',
    redirect:'error',credentials:'same-origin',body:JSON.stringify(body)})
  if(!res.ok)throw Error('Rejected')
  return res.json()
}
const context=()=>cast.framework.CastContext.getInstance()
function setup(appId) {
  if(!/^[A-F0-9]{8}$/.test(appId))return failed()
  window.__onGCastApiAvailable=available=>{
    if(!available)return failed()
    context().setOptions({receiverApplicationId:appId,autoJoinPolicy:chrome.cast.AutoJoinPolicy.PAGE_SCOPED})
    byId('connect').disabled=false
    statusText('Elige tu televisor o altavoz Cast.')
  }
  const sdk=document.createElement('script')
  sdk.src='https://www.gstatic.com/cv/js/sender/v1/cast_sender.js?loadCastFramework=1'
  sdk.onerror=failed
  document.head.append(sdk)
}
byId('pair').onsubmit=async e=>{
  e.preventDefault()
  const pin=byId('pin').value.trim()
  byId('pin').value=''
  try{
    await post('/pair',{pin})
    const meta=await (await fetch('/app.json',{redirect:'error'})).json()
    byId('pair').hidden=true
    byId('panel').hidden=false
    setup(meta.id)
  }catch{failed()}
}
byId('connect').onclick=async()=>{
  try{
    await context().requestSession()
    byId('disconnect').hidden=false
    statusText('Conectado. Busca una canción para escuchar.')
  }catch{failed()}
}
byId('disconnect').onclick=()=>{
  context().endCurrentSession(true)
  byId('disconnect').hidden=true
  statusText('Sesión de Cast finalizada.')
}
async function play(id){
  const session=context().getCurrentSession()
  if(!session){statusText('Elige primero un dispositivo.');return}
  try{
    const reply=await post('/sender/prepare',{id})
    const media=new chrome.cast.media.MediaInfo('duomusic-private','audio/mpeg')
    media.streamType=chrome.cast.media.StreamType.BUFFERED
    const metadata=new chrome.cast.media.MusicTrackMediaMetadata()
    metadata.title=reply.title;metadata.artist=reply.artist
    media.metadata=metadata
    const load=new chrome.cast.media.LoadRequest(media)
    load.customData={ticket:reply.ticket}
    await session.loadMedia(load)
    statusText('Reproduciendo '+reply.title+' · '+reply.artist)
  }catch{failed()}
}
byId('search').onsubmit=async e=>{
  e.preventDefault()
  byId('results').replaceChildren()
  try{
    const reply=await post('/sender/search',{q:byId('query').value})
    for(const t of reply.items){
      const li=document.createElement('li'),button=document.createElement('button')
      button.textContent=t.title+' · '+t.artist
      button.onclick=()=>void play(t.id)
      li.append(button);byId('results').append(li)
    }
    statusText(reply.items.length?'Elige una canción.':'Sin coincidencias.')
  }catch{failed()}
}
