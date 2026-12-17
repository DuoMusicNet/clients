const {defineConfig}=require('@playwright/test')
const path=require('node:path')
const external=!!process.env.DUO_LANDING
process.env.DUO_LANDING??='http://127.0.0.1:4180'
const url=new URL(process.env.DUO_LANDING)
if (url.origin!==process.env.DUO_LANDING || (url.protocol!=='https:' && !['127.0.0.1','localhost'].includes(url.hostname)))
  throw new Error('Use an HTTPS origin without path, or a loopback preview.')
module.exports=defineConfig({
  webServer:external?undefined:{command:'python3 scripts/preview.py',cwd:path.resolve(__dirname,'..'),url:process.env.DUO_LANDING,reuseExistingServer:false,timeout:15000},
  testDir:__dirname, testMatch:/\.spec\.cjs$/, workers:2,
  outputDir:process.env.DUO_TEST_OUTPUT||path.resolve(__dirname,'../.generated/public-tests'),
  timeout:25000, reporter:'list', use:{browserName:'chromium', reducedMotion:'reduce'}
})
