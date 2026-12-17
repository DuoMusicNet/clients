const {test, expect} = require('@playwright/test')
const path = require('node:path')
const base=process.env.DUO_LANDING
for (const width of [320,390,768,1280]){
  test('developer API browser '+width,async({page})=>{
    const errors=[]
    page.on('pageerror',e=>errors.push(e.message))
    await page.setViewportSize({width,height:900})
    await page.goto(base+'/desarrolladores')
    const fit=async()=>expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
    await expect(page.locator('#path')).toContainText('/module/v1')
    await page.getByLabel('Buscar una ruta').fill('catalog/search')
    await expect(page.locator('#path')).toContainText('/module/v1/catalog/search')
    await fit()
    if(process.env.DUO_SCREENSHOTS&&[1280,390].includes(width))await page.screenshot({path:path.join(process.env.DUO_SCREENSHOTS,'api-'+width+'.png')})
    await page.getByRole('button',{name:'Cuentas',exact:true}).click()
    await page.getByLabel('Buscar una ruta').fill('passkey/finish')
    await expect(page.locator('#path')).toHaveText('POST /v1/auth/passkey/finish')
    await page.getByRole('button',{name:'Ver mensajes de Jam',exact:false}).click()
    await expect(page.locator('#path')).toHaveText('GET /api/v1/connect')
    await expect(page.locator('details[open] pre')).toContainText('together')
    await fit()
    expect(errors).toEqual([])
  })
}
