import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import fs from 'node:fs/promises';
import path from 'node:path';
import {createServer} from 'node:http';
import {once} from 'node:events';
// Playwright and JSZip from kritzel-desktop/web/node_modules (`npm install` in this folder).
const require=createRequire(new URL('./package.json',import.meta.url));
const {chromium}=require('playwright');const JSZip=require('jszip');
const root=path.resolve(import.meta.dirname,'../..');
const out=path.join(root,'target/rust-web-qa');

test('shared Rust UI imports, draws pressure ink, rejects finger ink, exports and reopens', {timeout:180000}, async()=>{
 await fs.mkdir(out,{recursive:true});
 const zip=new JSZip();
 zip.file('doc.json',JSON.stringify({id:'shared-qa',title:'Gemeinsame UI',folder:'',created:0,modified:0,pages:[{id:'p',w:600,h:800,tpl:'BLANK'}],futureMeta:17}));
 zip.file('pages/p.json',JSON.stringify({elements:[],futurePage:true}));zip.file('future.bin',new Uint8Array([1,2,3]));
 const fixture=await zip.generateAsync({type:'nodebuffer'});
 const webRoot=path.join(root,'kritzel-desktop/web');
 const server=createServer(async(req,res)=>{
  try{
   const name=decodeURIComponent(new URL(req.url,'http://localhost').pathname);
   const file=path.resolve(webRoot,'.'+(name==='/'?'/index.html':name));
   if(!file.startsWith(webRoot+path.sep)){res.writeHead(403);res.end();return;}
   const bytes=await fs.readFile(file);const ext=path.extname(file);
   res.setHeader('Content-Type',ext==='.wasm'?'application/wasm':ext==='.js'?'text/javascript':'text/html');res.end(bytes);
  }catch{res.writeHead(404);res.end();}
 });
 server.listen(0,'127.0.0.1');await once(server,'listening');
 const url='http://127.0.0.1:'+server.address().port;
 const browser=await chromium.launch({headless:true,args:['--enable-unsafe-webgpu']});
 try {
  const page=await browser.newPage({viewport:{width:1400,height:864}});const errors=[];
  page.on('pageerror',e=>errors.push(String(e)));page.on('console',m=>{if(m.type()==='error')errors.push(m.text());});
  await page.goto(process.env.KRITZEL_WEB_URL??url);
  await page.waitForFunction(()=>document.querySelector('#status').textContent==='',null,{timeout:60000});
  await page.locator('#open').setInputFiles({name:'qa.kritzel',mimeType:'application/zip',buffer:fixture});
  await page.waitForFunction(()=>Object.keys(localStorage).some(k=>k.includes('/_data/import-')));
  await page.waitForTimeout(500);
  await page.screenshot({path:path.join(out,'editor.png')});
  const pen=async(type,x,y,pressure,buttons)=>page.locator('canvas').dispatchEvent(type,{pointerType:'pen',pointerId:71,clientX:x,clientY:y,pressure,buttons,button:0,bubbles:true,cancelable:true});
  await pen('pointerdown',500,300,0.2,1);await pen('pointermove',540,320,0.8,1);await pen('pointermove',580,330,0.5,1);await pen('pointerup',580,330,0,0);await pen('pointerleave',580,330,0,0);
  await page.waitForTimeout(200);await page.keyboard.press('Control+s');await page.waitForTimeout(200);
  const saved=async()=>{
   const base64=await page.evaluate(()=>{const k=Object.keys(localStorage).find(k=>k.includes('/_data/import-'));return localStorage.getItem(k);});
   const z=await JSZip.loadAsync(Buffer.from(base64,'base64'));return {z,p:JSON.parse(await z.file('pages/p.json').async('text'))};
  };
  let result=await saved();assert.equal(result.p.elements.length,1);assert.equal(result.p.elements[0].t,'s');
  assert.ok(result.p.elements[0].p.some((value,index)=>index%3===2 && Math.abs(value-0.8)<1e-6),'pen pressure preserved');
  const penTap=async(x,y)=>{await pen('pointerdown',x,y,0.3,1);await pen('pointerup',x,y,0,0);await pen('pointerleave',x,y,0,0);await page.waitForTimeout(120);};
  // Same pen pipeline must select toolbar icons, favorite sets and the add button.
  await penTap(1297,64);await page.screenshot({path:path.join(out,'settings-with-pen.png')});
  await page.keyboard.press('Escape');await page.waitForTimeout(100);
  await penTap(105,119);await penTap(105,827);
  const settings=await page.evaluate(()=>JSON.parse(atob(localStorage.getItem('kritzel.rust.files/browser/config.json'))).settings);
  assert.equal(settings.presetSet,1);assert.equal(JSON.parse(settings.presets1).length,1);
  await page.screenshot({path:path.join(out,'favorite-added-with-pen.png')});
  // Browser touch events use eframe's normal touch adapter. Stylus-only must leave ink unchanged.
  await page.evaluate(()=>{
   const target=document.querySelector('canvas');
   const touch=new Touch({identifier:31,target,clientX:600,clientY:400,pageX:600,pageY:400,screenX:600,screenY:400,force:0.5});
   target.dispatchEvent(new TouchEvent('touchstart',{touches:[touch],changedTouches:[touch],bubbles:true,cancelable:true}));
   target.dispatchEvent(new TouchEvent('touchend',{touches:[],changedTouches:[touch],bubbles:true,cancelable:true}));
  });
  await page.waitForTimeout(100);await page.keyboard.press('Control+s');await page.waitForTimeout(100);
  result=await saved();assert.equal(result.p.elements.length,1);
  const downloadEvent=page.waitForEvent('download');await page.evaluate(async()=>{const app=await import('./pkg/kritzel_ui.js');app.exportNotebook();});const download=await downloadEvent;
  await download.saveAs(path.join(out,'roundtrip.kritzel'));
  const exported=await JSZip.loadAsync(await fs.readFile(path.join(out,'roundtrip.kritzel')));
  assert.equal(JSON.parse(await exported.file('doc.json').async('text')).futureMeta,17);
  assert.equal(JSON.parse(await exported.file('pages/p.json').async('text')).futurePage,true);
  assert.deepEqual([...await exported.file('future.bin').async('uint8array')],[1,2,3]);
  await page.reload();await page.waitForFunction(()=>document.querySelector('#status').textContent==='');
  await page.screenshot({path:path.join(out,'library-reopened.png')});
  assert.deepEqual(errors,[]);
 } finally {await browser.close();await new Promise(resolve=>server.close(resolve));}
});
