'use strict'
// Local-only browser test. No SDK, TV, account or data leaves this Chromium context.
const {test}=require('node:test')
const assert=require('node:assert/strict')
const {chromium}=require('playwright')
const {readFile}=require('node:fs/promises')
const {join}=require('node:path')

test('private Cast web clients exchange only a short-lived track ticket',async()=>{
  const browser=await chromium.launch()
  const origin="https://cast.example.test"
  const ticket='a'.repeat(43),item='b'.repeat(24)
  const errors=[],reports=[]
  try{
    const sender=await browser.newPage({viewport:{width:375,height:720}})
    const receiver=await browser.newPage()
    for(const page of [sender,receiver]){
      page.setDefaultTimeout(5000)
      page.on('pageerror',e=>{errors.push(e.name);console.log('Web client error',e.message)})
      page.on('requestfailed',r=>console.log('Fixture delivery',new URL(r.url()).pathname,r.failure()?.errorText))
      await page.route('**/*',async route=>{
        const request=route.request(),u=new URL(request.url())
        const script=body=>route.fulfill({contentType:'text/javascript',body})
        const respond=data=>route.fulfill({contentType:'application/json',body:JSON.stringify(data)})
        if(u.hostname==="www.gstatic.com"&&u.pathname.endsWith('/cast_sender.js')){
          return script(`
            const service={setOptions(){},async requestSession(){},getCurrentSession(){return {async loadMedia(load){window.request=load}}},endCurrentSession(){}};
            window.cast={framework:{CastContext:{getInstance(){return service}}}}
            window.chrome=window.chrome||{}
            window.chrome.cast={AutoJoinPolicy:{PAGE_SCOPED:'page'},media:{
              MediaInfo:class{},MusicTrackMediaMetadata:class{},LoadRequest:class{constructor(m){this.media=m}},StreamType:{BUFFERED:'buffered'}}}
            window.__onGCastApiAvailable(true)
          `)
        }
        if(u.hostname==="www.gstatic.com"&&u.pathname.endsWith('/cast_receiver_framework.js')){
          return script(`
            const manager={setMessageInterceptor(type,f){window.intercept=f},getPlayerState(){return 'PLAYING'},getCurrentTimeSec(){return 12},
              stop(){window.stopped=true},addEventListener(type,f){window.finish=f}}
            window.cast={framework:{CastReceiverContext:{getInstance(){return {getPlayerManager(){return manager},start(){}}}},
              events:{EventType:{MEDIA_FINISHED:'finish'}},messages:{MessageType:{LOAD:'load'},MediaInformation:class{},
              MusicTrackMediaMetadata:class{},StreamType:{BUFFERED:'buffered'}}}}
          `)
        }
        if(u.origin!==origin){errors.push('external');return route.abort()}
        if(['/','/style.css','/sender.js','/receiver.html','/receiver.js'].includes(u.pathname)){
          const path=u.pathname==='/'?'sender.html':u.pathname.slice(1)
          const contentType=path.endsWith('.html')?'text/html':path.endsWith('.js')?'text/javascript':'text/css'
          return route.fulfill({contentType,body:await readFile(join(__dirname,path))})
        }
        if(u.pathname==='/pair')return respond({paired:true})
        if(u.pathname==='/app.json')return respond({id:'FFFFFFFF'})
        if(u.pathname==='/sender/search')return respond({items:[{id:'local:t_song',artist:'Sol',title:'Viento'}]})
        if(u.pathname==='/sender/prepare')return respond({ticket,title:'Viento',artist:'Sol'})
        if(u.pathname==='/receiver/claim'&&request.postDataJSON().ticket===ticket)return respond({item})
        if(u.pathname==='/receiver/report'){reports.push(request.postDataJSON());return respond({ok:true})}
        return route.abort()
      })
    }
    await sender.goto(origin)
    await sender.fill('#pin','test-only')
    await sender.getByRole('button',{name:'Vincular'}).click()
    await sender.locator('#connect').click()
    await sender.locator('#query').fill('Sol')
    await sender.getByRole('button',{name:'Buscar'}).click()
    await sender.getByRole('button',{name:'Viento · Sol'}).click()
    await sender.waitForFunction(()=>!!window.request)
    assert.equal(await sender.evaluate(()=>document.documentElement.scrollWidth),375)
    const request=await sender.evaluate(()=>window.request)
    assert.deepEqual(request.customData,{ticket})
    await receiver.goto(origin+'/receiver.html')
    const invalid=await receiver.evaluate(()=>window.intercept({media:{contentId:'bad'}}))
    assert.equal(invalid,null)
    const result=await receiver.evaluate(r=>window.intercept(r),request)
    assert.equal(result.media.contentUrl,origin+'/receiver/media/'+item)
    assert.equal(result.customData,null)
    assert(!JSON.stringify(result).includes(ticket))
    const reported=receiver.waitForResponse(r=>r.url().endsWith('/receiver/report'))
    await receiver.evaluate(()=>window.finish())
    await reported
    assert.deepEqual(reports.at(-1),{item,position:12,playing:true,buffering:false,stop:true,ack:null})
    assert.deepEqual(errors,[])
  }finally{await browser.close()}
})
