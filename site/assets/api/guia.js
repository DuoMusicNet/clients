'use strict'
const $=id=>document.getElementById(id)
const tabs=Array.from(document.querySelectorAll('[data-tab]'))
const specs={
  modulos:['module-openapi.json','El nodo llama a tu complemento con un token independiente. Usa /module/v1 como base.'],
  musica:['openapi.json','Usa la dirección del servidor de música. El catálogo, las listas y el audio pertenecen a la cuenta de ese nodo.'],
  cuentas:['accounts-openapi.json','La API de cuentas está en api.duomusic.net. Gestiona sesiones, invitaciones y servidores vinculados.']
}
const make=(tag,content='',style='')=>{
  const el=document.createElement(tag);el.className=style;el.textContent=content;return el
}
const cache=new Map()
let selected='',routes=[],tab='',schema=null
function expand(value,stack=new Set(),depth=0){
  if(!value||typeof value!=='object'||depth>9)return value
  if(typeof value.$ref==='string'){
    const name=value.$ref.split('/').pop()
    if(stack.has(name))return name
    const target=schema.components?.schemas?.[name]
    if(!target)return name
    const seen=new Set(stack);seen.add(name)
    return expand(target,seen,depth+1)
  }
  if(Array.isArray(value))return value.map(item=>expand(item,stack,depth+1))
  return Object.fromEntries(Object.entries(value).map(([key,v])=>[key,expand(v,stack,depth+1)]))
}
function block(label,value,open=false){
  const fold=make('details')
  fold.append(make('summary',label))
  const render=()=>{
    if(!fold.querySelector('pre'))fold.append(make('pre',JSON.stringify(expand(value),null,2)))
  }
  fold.ontoggle=()=>{if(fold.open)render()}
  if(open){fold.open=true;render()}
  $('details').append(fold)
}
function detail(item){
  const root=$('details')
  root.replaceChildren()
  root.scrollTop=0
  if(!item){root.append(make('p','Prueba con un término más corto o elige otro contrato.'));return}
  selected=item.key
  const heading=make('div','','row')
  const path=make('code',item.key,'request')
  path.id='path'
  const copy=make('button','Copiar ruta')
  copy.dataset.copy='path';copy.dataset.path=item.path
  heading.append(path,copy)
  const title=make('h2',item.spec.summary);title.lang='en'
  root.append(heading,title)
  const security=item.spec.security??schema.security??[]
  const auth=!security.length?'Acceso público':tab==='modulos'?'Token del complemento':tab==='musica'?'Sesión del servidor':'Sesión de DuoMusic'
  root.append(make('small',auth+' · Solo consulta'))
  if(item.spec.description){
    const text=make('p',item.spec.description);text.lang='en';root.append(text)
  }
  const op=item.spec
  if(op['x-websocket-messages']){
    block('Jam · acciones del cliente',schema.components.schemas.JamRequest)
    block('Jam · eventos del servidor',schema.components.schemas.JamEvent)
    block('Protocolo Connect',op['x-websocket-messages'])
  }
  if(op.parameters?.length)block('Parámetros',op.parameters)
  if(op.requestBody)block('Cuerpo de la petición',op.requestBody.content)
  block('Respuestas',op.responses,!op.parameters?.length&&!op.requestBody&&!op['x-websocket-messages'])
  if(security.length)block('Autenticación',security.map(option=>Object.keys(option).map(key=>schema.components.securitySchemes[key])))
}
function render(){
  const q=$('filter').value.toLowerCase().trim().split(/\s+/)
  const results=routes.filter(r=>q.every(word=>r.text.includes(word)))
  const current=results.find(r=>r.key===selected)??results[0]
  $('count').textContent=results.length+' de '+routes.length+' operaciones'
  $('paths').replaceChildren()
  $('paths').scrollTop=0
  for(const item of results){
    const btn=make('button','','path')
    btn.setAttribute('aria-current',String(item===current))
    btn.append(make('span',item.method,'http '+item.method.toLowerCase()),make('span',item.path))
    btn.onclick=()=>{
      document.querySelectorAll('.path').forEach(x=>x.setAttribute('aria-current',String(x===btn)))
      detail(item)
      if(matchMedia('(max-width:780px)').matches)$('details').focus()
    }
    $('paths').append(btn)
  }
  detail(current)
}
async function choose(key,term=''){
  if(!Object.hasOwn(specs,key))key='modulos'
  tab=key
  for(const btn of tabs)btn.setAttribute('aria-pressed',String(btn.dataset.tab===tab))
  const [file,context]=specs[key]
  $('context').textContent=context
  $('filter').value=term
  $('filter').disabled=true
  $('raw').href='/assets/api/'+file
  $('version').textContent=''
  $('count').textContent='Cargando rutas…'
  $('paths').replaceChildren()
  $('details').replaceChildren()
  try{
    if(!cache.has(key)){
      const answer=await fetch('/assets/api/'+file,{cache:'no-cache',credentials:'omit',redirect:'error'})
      if(!answer.ok)throw Error()
      cache.set(key,await answer.json())
    }
    if(key!==tab)return
    schema=cache.get(key)
    $('version').textContent=schema.info.version
    routes=[]
    for(const [suffix,methods] of Object.entries(schema.paths)){
      const path=(key==='modulos'?'/module/v1':'')+(suffix==='/'&&key==='modulos'?'':suffix)
      for(const [verb,spec] of Object.entries(methods)){
        if(!['get','put','post','patch','delete','head'].includes(verb))continue
        const method=verb.toUpperCase()
        const route=method+' '+path
        routes.push({key:route,method,path,spec,text:[route,spec.summary,spec.description].join(' ').toLowerCase()})
      }
    }
    selected=''
    $('filter').disabled=false
    render()
  }catch{if(key===tab)$('count').textContent='No se ha podido cargar el contrato. Pulsa de nuevo la pestaña.'}
}
for(const button of tabs)button.onclick=()=>{
  history.replaceState(null,'','#'+button.dataset.tab)
  void choose(button.dataset.tab)
}
$('filter').oninput=render
document.addEventListener('click',async e=>{
  const button=e.target.closest('button[data-copy]')
  if(!button)return
  const normal=button.dataset.copy==='path'?'Copiar ruta':'Copiar'
  try{
    await navigator.clipboard.writeText(button.dataset.path||$(button.dataset.copy).textContent)
    button.textContent='Copiado'
  }catch{button.textContent='Selecciona el texto'}
  window.setTimeout(()=>{button.textContent=normal},2000)
})
$('protocol').onclick=async()=>{
  await choose('musica','/api/v1/connect')
  const first=$('details').querySelector('details')
  if(first)first.open=true
  $('explorar').scrollIntoView()
}
void choose(location.hash.slice(1))
