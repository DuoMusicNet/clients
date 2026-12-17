const {test, expect} = require('@playwright/test')
const path = require('node:path')
const base=process.env.DUO_LANDING
test.use({browserName:'chromium',reducedMotion:'reduce'})
for(const width of [1440,390,320,768,1024,1280,890,800,550,412]){
 test('home '+width,async({page})=>{
  const errors=[],loads=[]
  page.on('pageerror',e=>errors.push(e.message))
  page.on('request',req=>{if(req.url().includes('.mp3')) loads.push(req.url())})
  await page.setViewportSize({width,height:width>900?960:860})
  await page.goto(base+'/',{waitUntil:'networkidle'})
  await expect(page.getByRole('heading',{level:1})).toBeVisible()
  expect(loads).toHaveLength(0)
  expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
  await expect(page.getByRole('button',{name:'Reproducir Marea violeta'})).toBeVisible()
  if(process.env.DUO_SCREENSHOTS&&[1440,390,320,800].includes(width))await page.screenshot({path:path.join(process.env.DUO_SCREENSHOTS,'front-'+width+'.png')})
  if(width<791){
   await page.getByRole('button',{name:'Abrir menú'}).click()
   await expect(page.getByRole('link',{name:'Cómo funciona'})).toBeVisible()
   await page.keyboard.press('Escape')
   await expect(page.getByRole('link',{name:'Cómo funciona'})).toBeHidden()
  }
  if([1440,390].includes(width)){
   await page.getByRole('button',{name:'Reproducir Marea violeta'}).click()
   await expect.poll(()=>page.locator('audio').evaluate(a=>a.currentTime),{timeout:8000}).toBeGreaterThan(.1)
   await page.getByRole('button',{name:'Pausar Marea violeta'}).click()
   await expect(page.locator('audio')).toHaveJSProperty('paused',true)
   await page.getByRole('slider').press('End')
   await page.getByRole('button',{name:'Pista siguiente'}).click()
   await expect(page.getByRole('button',{name:'Pausar Luz de sal'})).toBeVisible()
   await page.getByRole('button',{name:'Pista anterior'}).click()
   await expect(page.getByRole('button',{name:'Pausar Marea violeta'})).toBeVisible()
   await page.getByRole('button',{name:'Pausar Marea violeta'}).click()
   await page.getByText('¿Por dónde viaja mi música?').click()
   await expect(page.getByText(/Cuando te conectas directamente/)).toBeVisible()
  }
  expect(errors).toEqual([])
 })
}
