const {test, expect} = require('@playwright/test')
const path = require('node:path')
const base=process.env.DUO_LANDING
const live=base.startsWith('https://')
test.use({browserName:'chromium',reducedMotion:'reduce'})
for(const route of ['server/es','server/en','downloads']){
 for(const width of [390,1280,320,860,720]){
  test(route+' '+width,async({page})=>{
   const errors=[]
   page.on('pageerror',e=>errors.push(e.message))
   page.on('response',resp=>{if(resp.status()>=400&&live) errors.push(resp.status()+' '+resp.url())})
   await page.setViewportSize({width,height:width>900?960:860})
   const response = await page.goto(base+'/'+route,{waitUntil:'networkidle'})
   expect(response.status()).toBe(200)
   await expect(page.getByRole('heading',{level:1})).toBeVisible()
   await expect(page.locator('html')).toHaveAttribute('lang',route.endsWith('/en')?'en':'es')
   const verify=async()=>{
    expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
    expect(await page.evaluate(()=>Array.from(document.querySelectorAll('img')).every(el=>el.complete && el.naturalWidth))).toBe(true)
    expect(await page.evaluate(()=>Array.from(document.querySelectorAll('a[href^="#"]')).every(a=>document.getElementById(a.hash.slice(1))!==null))).toBe(true)
   }
   await verify()
   if(process.env.DUO_SCREENSHOTS&&[1280,390].includes(width))await page.screenshot({path:path.join(process.env.DUO_SCREENSHOTS,route.replace('/','-')+'-'+width+'.png')})
   if(width<791){
    await page.getByRole('button',{name:route.endsWith('en')?'Open menu':'Abrir menú'}).click()
    await expect(page.locator('#navigation a[aria-current=page]')).toBeVisible()
    await page.keyboard.press('Escape')
   }
   if(route.startsWith('server')){
    const res=await page.request.get(base+'/releases/server.json')
    expect(res.status()).toBe(200)
    const data=await res.json()
    expect(data.tag_name).toMatch(/^v\d+\.\d+\.\d+$/)
    expect(data.assets).toHaveLength(3)
    const links=page.locator('a[href$=".tar.gz"]')
    await expect(links).toHaveCount(2)
    for(const asset of data.assets){
      const h=new URL(asset.browser_download_url)
      expect(h.origin).toBe('https://duomusic.net')
      const a=page.locator('a[href="'+h.pathname+'"]').first()
      await expect(a).toBeVisible()
      if(h.pathname.endsWith('.gz')){
       const box=a.locator('xpath=ancestor::article')
       await box.locator('summary').click()
       await expect(box.locator('code')).toHaveText(asset.sha256)
      }
    }
    await page.locator('.commands').last().locator('summary').click()
    await expect(page.locator('.commands').last().locator('pre')).toContainText('arm64.tar.gz')
    await verify()
   }else{
    for(const os of ['android','ios','desktop']){
      await expect(page.locator('#source-'+os)).toHaveAttribute('href','https://github.com/DuoMusicNet/clients/tree/main/'+os)
    }
    await expect(page.locator('a[href$=".apk"], a[href$=".ipa"]')).toHaveCount(0)
   }
   expect(errors).toEqual([])
  })
 }
}
test('language negotiation and download policy',async({request})=>{
 for(const [client,lang] of [['es-MX,es;q=0.8','es'],['fr-FR,es;q=0.8','en'],['en','en']]){
  const resp=await request.get(base+'/server',{headers:{'Accept-Language': client}})
  expect((await resp.text()).includes('<html lang="'+lang+'">')).toBe(true)
  expect(resp.headers().vary?.toLowerCase()).toContain('accept-language')
 }
 for(const name of ['DuoMusic-Nodo-1.5.0-linux-amd64.tar.gz','DuoMusic-Nodo-1.5.0-linux-arm64.tar.gz','node.env','foo.txt','index.html']){
  expect((await request.head(base+'/releases/server/'+name)).status()).toBe(404)
 }
})
