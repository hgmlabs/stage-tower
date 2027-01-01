import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {JSDOM} from 'jsdom'
import {setTimeout as delay} from 'node:timers/promises'

const html=readFileSync('dist/index.html','utf8')
const program=readFileSync('dist'+html.match(/src="(\/assets\/[^"]+\.js)"/)[1],'utf8')
const project={id:'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',name:'Commerce'}
const server={projectId:project.id,tags:[],id:'11111111-1111-4111-8111-111111111111',profile:{name:'Fixture',host:'127.0.0.1',username:'lab',port:2222,authentication:'password', timeout:60}}

async function waitFor(find) {
  for(let i=0;i<200;i++){
    const match=find()
    if(match)return match
    await delay(5)
  }
  assert.fail('Missing UI state '+String(find))
}

async function desktop(t,remote,{connect=true,servers=[server],projects=[project],onConnect,onDisconnect,preferences,checkUpdate,interval}={}) {
  const dom=new JSDOM(html,{url:'https://test.invalid/',runScripts:'outside-only',pretendToBeVisual:true})
  t.after(()=>dom.window.close())
  const {window}=dom
  const doc=window.document
  if(interval)window.setInterval=interval
  window.ResizeObserver=class {
    constructor(update){this.update=update}
    observe(){window.addEventListener('resize',this.update)}
    disconnect(){window.removeEventListener('resize',this.update)}
  }
  window.HTMLDialogElement.prototype.showModal=function(){this.open=true}
  window.HTMLDialogElement.prototype.close=function(){this.open=false}
  window.__TAURI_INTERNALS__={transformCallback:()=>1,unregisterCallback:()=>{},invoke:async(command,args)=>{
    if(command==='check_app_update')return checkUpdate ? checkUpdate() : null
    if(command==='list_servers')return {projects,servers:servers.map(item=>({projectId:project.id,tags:[],...item}))}
    if(command==='unresolved_runs')return []
    if(command==='connect')return onConnect?onConnect(args):'/home/lab'
    if(['last_folder','remember_folder','remember_choice'].includes(command))return preferences?.(command,args)??null
    if(command==='disconnect')return onDisconnect?.(args)
    return remote(command,args)
  }}
  window.eval(program)
  const button=name=>[...doc.querySelectorAll('button')].find(node=>
    node.getAttribute('aria-label')===name || node.textContent.trim()===name || node.textContent.startsWith(name+'lab@'))
  const click=async name=>{
    const node=await waitFor(()=>button(name))
    assert.equal(node.disabled,false,name)
    node.click()
    if(name==='Review changes') {
      await waitFor(()=>doc.querySelector('dialog[open][aria-label="Review deployment"], .script-row [role=alert]'))
      return
    }
    await delay(10)
  }
  if(connect) {
    await click('Connect Fixture')
  }
  return {click,button,doc,window}
}

test('S11: importing a host alias replaces the displayed and saved port for new and edited profiles',async t=>{
  const saved=[]
  let port=49580
  const {doc,click}=await desktop(t,async(command,{profile,alias})=>{
    if(command==='import_alias'){
      assert.equal(alias,'test-host')
      return {...server.profile,name:alias,alias,port,authentication:'privateKey',identityFile:'/fixture/key'}
    }
    if(command==='add_server'||command==='edit_server'){
      saved.push(profile)
      return {id:'22222222-2222-4222-8222-222222222222',profile,projectId:project.id,tags:[]}
    }
    throw Error('Unexpected operation '+command)
  },{connect:false})
  const portField='.host-fields input[type=number]'
  await click('Add server')
  assert.equal(doc.querySelector(portField).value,'22')
  doc.querySelector('.advanced').open=true
  await type(doc,'.advanced input','test-host')
  await click('Import from file…')
  assert.equal(doc.querySelector(portField).value,'49580')
  assert.equal(doc.querySelector('select[aria-label="Authentication"]').value,'privateKey')
  await click('Save server')
  await click('Edit test-host')
  port=49581
  await click('Import from file…')
  assert.equal(doc.querySelector(portField).value,'49581')
  await click('Save server')
  assert.deepEqual(saved.map(value=>value.port),[49580,49581])
  assert(saved.every(value=>value.host==='127.0.0.1'&&value.identityFile==='/fixture/key'))
})

test('T02: failed paths stay in the picker and subfolders require root confirmation',async t=>{
  const {doc,click,button}=await desktop(t,async(command,{path})=>{
    if(command==='browse'){
      if(path.endsWith('/denied'))throw 'Permission denied'
      return {path,entries:path==='/home/lab'?[
        {name:'Shop A',repository:'checkout'},{name:'origin.git',repository:'bare'},{name:'denied',repository:null}
      ]:[{name:'src',repository:null}]}
    }
    if(command==='resolve_folder') {
      if(path==='/home/lab')throw 'Not a checkout'
      return {selected:path,root:'/home/lab/Shop A'}
    }
    if(command==='branches')return {branches:[],root:'/home/lab/Shop A'}
    throw 'Unexpected operation'
  })
  const checkout=await waitFor(()=>button('Shop A'))
  for(const row of [checkout,button('origin.git'),button('denied')]){
    const folder=row.querySelector('svg.folder-icon')
    assert.equal(folder.getAttribute('stroke-width'),'1')
    assert.equal(folder.querySelector('path').getAttribute('vector-effect'),'non-scaling-stroke')
    assert(folder.classList.contains(row.title?'lucide-folder-git-2':'lucide-folder'))
    assert(!folder.querySelector('svg'))
    assert(!row.querySelector('.folder-name svg'))
  }
  assert.equal(checkout.getAttribute('aria-label'),'Shop A, Git working folder')
  assert.equal(button('origin.git').title,'Bare Git repository')
  await click('denied')
  assert.match(doc.body.textContent,/Permission denied/)
  await click('Select folder')
  assert.match(doc.body.textContent,/Not a checkout/)
  assert(!button('Reset and deploy'))
  await click('Shop A')
  await click('src')
  await click('Select folder')
  assert(doc.querySelector('dialog[open]').textContent.includes('/home/lab/Shop A'))
  assert(!button('Change folder'))
  await click('Cancel')
  await click('Parent folder')
  await click('Select folder')
  assert(button('Change folder'))
  await click('Disconnect')
  assert(!doc.body.textContent.includes('Shop A'))
  assert(button('Connect Fixture'))
})

function sample(root,names=['main','master','trunk','feature/cart','fix/tax','fix/included','release']) {
  return {root,origin:'/home/lab/test.git',head:'1'.repeat(40),current:'main',primary:'main',
    branches:names.map((name,i)=>({name,remote:name==='release'?null:String(i+1).repeat(40),
      local:['main','release'].includes(name)?'1'.repeat(40):null}))}
}

function repository(list) {
  return async (command,{path})=>{
    if(command==='browse')return {path,entries:path==='/home/lab'?
      ['Shop A','Shop B'].map(name=>({name,repository:'checkout'})):[]}
    if(command==='resolve_folder')return {selected:path,root:path}
    if(command==='branches')return list(path)
    if(command==='inspect_branch')return {kind:'commits',items:[],more:false}
    throw Error('Unexpected operation '+command)
  }
}

test('T03: delayed A cannot replace B, refresh removes deleted branches and hides stale results on error',async t=>{
  let resolveA
  const slowA=new Promise(resolve=>{resolveA=resolve})
  let refresh=0
  const {doc,click,button}=await desktop(t,repository(path=>{
    if(path.endsWith('Shop A'))return slowA
    refresh++
    if(refresh===3)throw 'Git cannot fetch origin.'
    return sample(path,refresh===1?['main','only-b','obsolete']:['main','only-b'])
  }))
  await click('Shop A')
  await click('Select folder')
  assert.match(doc.body.textContent,/Fetching branches/)
  await click('Change folder')
  await click('Shop B')
  await click('Select folder')
  await waitFor(()=>doc.body.textContent.includes('obsolete'))
  resolveA(sample('/home/lab/Shop A',['main','only-a']))
  await delay(25)
  assert(!doc.body.textContent.includes('only-a'))
  assert.match(doc.body.textContent,/only-b/)
  await click('Refresh')
  await waitFor(()=>refresh===2 && doc.body.textContent.includes('only-b'))
  assert(!doc.body.textContent.includes('obsolete'))
  await click('Refresh')
  await waitFor(()=>doc.body.textContent.includes('Git cannot fetch'))
  assert(!doc.body.textContent.includes('only-b'))
  assert(!button('Reset and deploy'))
})

async function select(doc,field,value) {
  const node=await waitFor(()=>doc.querySelector('select[aria-label="'+field+'"]'))
  node.value=value
  assert.equal(node.value,value)
  node.dispatchEvent(new doc.defaultView.Event('change',{bubbles:true}))
  await delay(10)
}
async function type(doc,selector,value) {
  const field=await waitFor(()=>doc.querySelector(selector))
  const window=doc.defaultView
  Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype,'value').set.call(field,value)
  field.dispatchEvent(new window.Event('input',{bubbles:true}))
  await delay(10)
}
async function openShop(t,backend) {
  const app=await desktop(t,backend)
  await app.click('Shop A')
  await app.click('Select folder')
  await waitFor(()=>app.doc.querySelector('.branch-table'))
  return app
}

async function moveGrip(doc,name,key) {
  const grip=[...doc.querySelectorAll('.order .drag-grip')].find(item=>item.getAttribute('aria-label')==='Merge position for '+name)
  assert(grip,'Missing drag handle for '+name)
  grip.focus()
  grip.dispatchEvent(new doc.defaultView.KeyboardEvent('keydown',{key,bubbles:true,cancelable:true}))
  await delay(10)
  assert.equal(doc.activeElement,grip)
}

test('T04 and T07: base, local target, filter and source order stay independent',async t=>{
  let saved=null
  const serve=repository(path=>({...sample(path),saved,primary:null}))
  const {doc,click,button}=await openShop(t,(command,args)=>{
    if(command==='save_base'){saved=args.base;return}
    return serve(command,args)
  })
  const base=()=>doc.querySelector('[aria-label="Remote base"]').value
  const target=()=>doc.querySelector('[aria-label="Local target"]').value
  const order=()=>[...doc.querySelectorAll('.order strong')].map(node=>node.textContent)
  assert.equal(base(),'')
  await select(doc,'Remote base','master')
  await select(doc,'Local target','trunk')
  assert.equal(saved,'master')
  assert(!button('Add master')&&!button('Add trunk')&&!button('Add release'))
  assert.deepEqual(order(),[])
  await type(doc,'input[type=search]','Cart')
  assert(!button('Add fix/tax'))
  await click('Add feature/cart')
  assert(!button('Add feature/cart'))
  await type(doc,'input[type=search]','')
  await click('Add fix/tax')
  await moveGrip(doc,'fix/tax','ArrowUp')
  assert.deepEqual(order(),['fix/tax','feature/cart'])
  assert.equal(base(),'master')
  assert.equal(target(),'trunk')
  assert.match(doc.body.textContent,/Create trunk at origin\/master/)
  await click('Remove fix/tax')
  await select(doc,'Local target','feature/cart')
  assert.deepEqual(order(),[])
  assert(!button('Add feature/cart'))
  await click('Refresh')
  assert.equal(base(),'master')
  assert.equal(target(),'')
  saved='missing'
  await click('Refresh')
  assert.equal(base(),'')
})

test('T04: no supported remote base disables all sources',async t=>{
  const {doc,button}=await openShop(t,repository(path=>sample(path,['release','feature/cart'])))
  assert(doc.querySelector('[aria-label="Remote base"]').disabled)
  await select(doc,'Local target','release')
  assert(button('Add feature/cart').disabled)
})

function mockReview(selection,id) {
  return {id,selection,snapshot:{current:'main',head:'1'.repeat(40),staged:['staged.txt'],
    unstaged:['changed.txt'],untracked:['move.me'],ignored:1,script:selection.script,lost:['c'.repeat(40)]}}
}
const scriptInput='[aria-label="Update script"]'
test('DT-15: review shows exact inputs, editing revokes approval and invalid scripts hide start',async t=>{
  const serve=repository(path=>sample(path))
  const revoked=[]
  let number=0
  const {doc,click,button}=await openShop(t,async(command,args)=>{
    if(command==='save_base')return
    if(command==='review'){
      if(args.selection.script==='/invalid')throw 'Invalid executable'
      return mockReview(args.selection,String(++number))
    }
    if(command==='cancel_review')return revoked.push(args.id)
    return serve(command,args)
  })
  await select(doc,'Remote base','master')
  await select(doc,'Local target','trunk')
  await type(doc,scriptInput,'/scripts/update')
  assert(button('Review changes').disabled)
  await click('Add feature/cart')
  await click('Add fix/tax')
  await click('Review changes')
  const review=()=>doc.querySelector('dialog[open]')
  for(const detail of ['lab@127.0.0.1','/home/lab/Shop A','Create trunk at origin/master','/scripts/update',
    'staged.txt','changed.txt','move.me','2'.repeat(40),'4'.repeat(40),'5'.repeat(40)])assert(review().textContent.includes(detail),detail)
  await click('Cancel')
  assert(!review())
  for(const change of [
    ()=>type(doc,scriptInput,'/scripts/update2'),
    ()=>select(doc,'Remote base','main'),
    ()=>select(doc,'Local target','release'),
    ()=>moveGrip(doc,'fix/tax','ArrowUp'),
    ()=>click('Remove fix/tax'),
    ()=>type(doc,scriptInput,'/invalid')
  ]){
    await click('Review changes')
    assert(review())
    await change()
    assert(!review())
  }
  assert.deepEqual(revoked,['1','2','3','4','5','6','7'])
  await click('Review changes')
  assert.match(doc.body.textContent,/Invalid executable/)
  assert(!button('Reset and deploy'))
})

async function prepareRun(t,deploy) {
  let request
  const serve=repository(path=>sample(path))
  const app=await openShop(t,(command,args)=>{
    if(command==='review') {
      request=mockReview(args.selection,'aaaaaaaa-1111-4188-8000-111111111111')
      return request
    }
    if(command==='deploy')return deploy(args,request)
    return serve(command,args)
  })
  await select(app.doc,'Local target','release')
  await app.click('Add feature/cart')
  await type(app.doc,scriptInput,'/scripts/update')
  await app.click('Review changes')
  return app
}
function receipt(request,fields={}) {
  return {...request.selection,id:request.id,target:request.selection.target.name,old:request.selection.target.local,
    current:'release',finalCommit:'f'.repeat(40),gitCommit:'f'.repeat(40),git:'succeeded',script:'succeeded',exitCode:0,
    outcome:'succeeded',merges:[{...request.selection.sources[0],outcome:'merged',after:'f'.repeat(40),conflicts:[]}],
    startedAt:1700000000000,finishedAt:1700000009000,...fields}
}

test('DT-20: confirmation sends one review ID, no mutable selection, and separates script failure',async t=>{
  const calls=[]
  const {doc,button,click}=await prepareRun(t,(args,request)=>{
    calls.push(args)
    return receipt(request,{outcome:'failed',script:'failed',exitCode:7,reason:'The update script failed.'})
  })
  assert.equal(calls.length,0)
  const start=button('Reset and deploy')
  start.click()
  start.click()
  await waitFor(()=>button('Refresh branches'))
  assert.equal(calls.length,1)
  assert(!calls[0].selection && !calls[0].script)
  assert.equal(calls[0].id,'aaaaaaaa-1111-4188-8000-111111111111')
  assert.match(doc.body.textContent,/Git succeeded/)
  assert.match(doc.body.textContent,/Script failed · Exit 7/)
  assert(!button('Reset and deploy'))
  await click('Refresh branches')
  assert(button('Review changes').disabled)
})

test('T13: read-only channel excludes stale and duplicate events and keeps the UI responsive',async t=>{
  let release
  const signal=new Promise(resolve=>{release=resolve})
  const {doc,click,button}=await prepareRun(t,async({id,progress},request)=>{
    progress.onmessage({id:'another',sequence:1,kind:'output',text:'stale'})
    progress.onmessage({id,sequence:1,kind:'step',text:'scriptRunning'})
    progress.onmessage({id,sequence:1,kind:'output',text:'duplicate'})
    for(let sequence=2;sequence<=131;sequence++)progress.onmessage({id,sequence,kind:'output',text:'Build complete.'})
    progress.onmessage({id,sequence:132,kind:'output',text:'<i>text only</i>'})
    await signal
    return receipt(request)
  })
  let lockedAtFirstLog
  const observer=new doc.defaultView.MutationObserver(()=>{
    if(!doc.querySelector('[role=log]'))return
    lockedAtFirstLog=button('Switch user').disabled && button('Open terminal').disabled
    observer.disconnect()
  })
  observer.observe(doc.body,{childList:true,subtree:true})
  t.after(()=>observer.disconnect())
  await click('Reset and deploy')
  const log=await waitFor(()=>doc.querySelector('[role=log]'))
  assert.equal(lockedAtFirstLog,true)
  assert.equal(log.children.length,100)
  assert(!log.querySelector('i,input,textarea,button,[contenteditable]'))
  assert.match(log.textContent,/<i>text only<\/i>/)
  assert(!log.textContent.includes('duplicate') && !log.textContent.includes('stale'))
  assert(!button('Reset and deploy'))
  assert(!button('Disconnect').disabled)
  assert(button('Switch user').disabled)
  release()
  await waitFor(()=>button('Refresh branches'))
  assert.match(doc.body.textContent,/Deployment complete/)
  await waitFor(()=>!button('Switch user').disabled)
  assert(!button('Open terminal').disabled)
})

test('T13: a valid unusual source name remains literal branch text',async t=>{
  const name="feature/A&B;v2<sale>'"
  const {doc,click}=await openShop(t,repository(path=>sample(path,['main','release',name])))
  await select(doc,'Local target','release')
  await click('Add '+name)
  assert.equal(doc.querySelector('.order strong').textContent,name)
  assert(!doc.querySelector('sale'))
})

test('S01: the server row connects and its edit and remove actions stay separate',async t=>{
  const second={id:'22222222-2222-4222-8222-222222222222',profile:{...server.profile,name:'Other',username:'other',port:2201}}
  const commands=[]
  const {doc,click,button}=await desktop(t,repository(path=>sample(path)),{
    connect:false, servers:[server,second],
    onConnect:args=>{
      commands.push(args)
      return '/home/lab'
    }
  })
  await waitFor(()=>doc.querySelectorAll('.server-row').length===2)
  for(const [index,name] of ['Fixture','Other'].entries()){
    const item=doc.querySelectorAll('.server-item')[index]
    assert.deepEqual([...item.querySelectorAll('button')].map(b=>b.getAttribute('aria-label')),
      ['Connect '+name,'Edit '+name,'Remove '+name])
    assert.equal(item.querySelector('button.server-row strong').textContent,name)
  }
  assert(!button('Test connection'))
  await click('Edit Other')
  assert(button('Test connection'))
  await click('Cancel')
  await click('Remove Other')
  assert.match(doc.querySelector('dialog').textContent,/Remove Other/)
  await click('Cancel')
  assert.deepEqual(commands,[])
  button('Connect Other').querySelector('strong').click()
  await waitFor(()=>button('Disconnect'))
  assert.equal(commands.length,1)
  assert.equal(commands[0].serverId,second.id)
  assert.equal(commands[0].testOnly,false)
  assert.equal(commands[0].draft,undefined)
  await click('Disconnect')
  assert(button('Connect Fixture'))
  assert(!doc.querySelector('.picker'))
})

test('S01: Add and Edit test the current fields without saving or starting a workspace',async t=>{
  const attempts=[]
  const writes=[]
  const {doc,click,button}=await desktop(t,command=>writes.push(command),{
    connect:false,
    onConnect:args=>{
      attempts.push(args)
      if (args.draft.profile.host==='bad.example')throw 'Connection refused'
    }
  })
  await click('Add server')
  await click('Test connection')
  assert.equal(attempts.length,0)
  await type(doc,'input[aria-label="Server name"]',' Gateway ')
  await type(doc,'input[aria-label=Host]','bad.example')
  await type(doc,'input[aria-label=Username]','lab')
  await click('Test connection')
  await waitFor(()=>doc.querySelector('dialog [role=alert]'))
  assert.match(doc.querySelector('dialog').textContent,/Connection refused/)
  await type(doc,'input[aria-label=Host]','127.0.0.1')
  assert(!doc.querySelector('dialog [role=alert]'))
  await click('Test connection')
  const result=await waitFor(()=>doc.querySelector('dialog [role=status]'))
  assert.equal(result.textContent,'Connection test passed')
  assert.equal(attempts[1].serverId,undefined)
  assert.equal(attempts[1].draft.profile.name,'Gateway')
  assert.equal(attempts[1].draft.profile.host,'127.0.0.1')
  assert.equal(attempts[1].draft.projectId,project.id)
  await click('Cancel')
  assert(!button('Connect Gateway'))

  await click('Edit Fixture')
  await type(doc,'.host-fields input[type=number]','2298')
  await click('Test connection')
  await waitFor(()=>doc.querySelector('dialog [role=status]'))
  assert.equal(attempts[2].serverId,server.id)
  assert.equal(attempts[2].draft.profile.port,2298)
  assert(attempts.every(attempt=>attempt.testOnly))
  await type(doc,'input[aria-label=Username]','another')
  assert(!doc.querySelector('dialog [role=status]'))
  await click('Cancel')
  assert.match(button('Connect Fixture').textContent,/lab@.*Port 2222/)
  assert.deepEqual(writes,[])
  assert(!doc.querySelector('.picker'))
})

test('S12: canceling a form test or closing its dialog stops only its own pending login',async t=>{
  const pending=[]
  const stopped=[]
  const {click,button,doc}=await desktop(t,()=>assert.fail('Unexpected save'),{
    connect:false,
    onConnect:({attempt})=>new Promise(resolve=>pending.push({attempt,resolve})),
    onDisconnect:({attempt})=>stopped.push(attempt)
  })
  await click('Edit Fixture')
  await click('Test connection')
  assert(button('Save server').disabled)
  await click('Cancel test')
  await click('Test connection')
  pending[0].resolve()
  await delay(10)
  assert(button('Cancel test'))
  assert(!doc.querySelector('.test-passed'))
  await click('Close')
  await waitFor(()=>stopped.length===2)
  assert.deepEqual(stopped,pending.map(item=>item.attempt))
  pending[1].resolve()
  await click('Edit Fixture')
  assert(!doc.querySelector('dialog [role=status]'))
})

const accountInput='[aria-label="Server username"]'

test('T02: user change checks the name, retains a denied workspace and discards the prior selection on success',async t=>{
  const switches=[]
  const folders=[]
  const serve=repository(path=>sample(path))
  const {doc,click,button}=await openShop(t,async (command,args)=>{
    if(command==='switch_user'){
      switches.push(args)
      if(args.username==='denied')throw 'No sudo access'
      return args.username
        ? {attempt:'other-id',home:'/home/www-data',runAs:'www-data'}
        : {attempt:'back-id',home:'/home/lab',runAs:null}
    }
    if(command==='browse')folders.push([args.attempt,args.path])
    if(command==='review')return mockReview(args.selection,'tested')
    if(command==='cancel_review')return
    return serve(command,args)
  })
  await select(doc,'Local target','release')
  await type(doc,scriptInput,'/test/old')
  await click('Add feature/cart')
  await click('Switch user')
  assert(button('Switch').disabled)
  for(const value of ['lab','-u','ops;id','sudo su user','../ops']){
    await type(doc,accountInput,value)
    assert(button('Switch').disabled)
  }
  assert.equal(switches.length,0)
  await type(doc,accountInput,'denied')
  await click('Switch')
  assert.match(doc.body.textContent,/No sudo access/)
  await click('Cancel')
  assert.equal(doc.querySelector(scriptInput).value,'/test/old')
  assert(!button('Review changes').disabled)
  await click('Switch user')
  await type(doc,accountInput,'www-data')
  await click('Switch')
  await waitFor(()=>button('Select folder')?.disabled===false)
  assert.deepEqual(folders.at(-1),['other-id','/home/www-data'])
  assert.match(doc.body.textContent,/Working as www-data/)
  assert(!doc.querySelector(scriptInput))
  assert(!button('Review changes'))
  assert(!button('Reset and deploy'))
  await click('Select folder')
  await waitFor(()=>doc.querySelector(scriptInput))
  assert.equal(doc.querySelector(scriptInput).value,'')
  assert.equal(doc.querySelector('[aria-label="Local target"]').value,'')
  await select(doc,'Local target','release')
  await type(doc,scriptInput,'/test/new')
  await click('Add feature/cart')
  await click('Review changes')
  assert.match(doc.querySelector('dialog[open]').textContent,/Run aswww-data · sudo/)
  await click('Cancel')
  await click('Switch user')
  await click('Return to lab')
  await waitFor(()=>button('Select folder')?.disabled===false)
  assert.deepEqual(folders.at(-1),['back-id','/home/lab'])
  assert(!doc.querySelector('.account-indicator'))
  assert.deepEqual(switches.map(s=>s.username),['denied','www-data',null])
  assert.equal(switches.at(-1).attempt,'other-id')
  assert(switches.every(s=>Object.keys(s).sort().join(',')==='attempt,username'))
})

test('S12: canceling a pending sudo change preserves the SSH login and reports no password to the UI',async t=>{
  let reject
  let original
  const {doc,click,button}=await desktop(t,async (command,args)=>{
    if(command==='browse'){original=args.attempt; return {path:args.path,entries:[]}}
    if(command==='switch_user')return new Promise((_,no)=>{reject=no})
    if(command==='cancel_switch'){
      assert.equal(args.attempt,original)
      return reject('User switch canceled.')
    }
    throw Error('Unexpected command '+command)
  })
  await click('Switch user')
  await type(doc,accountInput,'alternate')
  await click('Switch')
  assert(button('Switching…').disabled)
  assert(!doc.querySelector('input[type=password]'))
  await click('Cancel')
  assert.match(doc.body.textContent,/User switch canceled/)
  await click('Close')
  assert.equal(doc.querySelector('[aria-label="Absolute server folder"]').value,'/home/lab')
  assert(button('Select folder'))
})

test('T12: history checks match the SSH and working accounts, including records from before user switching',async t=>{
  const endpoint={server:server.id,username:'lab',host:server.profile.host,port:server.profile.port}
  const root='/home/deployer/Shop A'
  const record={root,base:{name:'main'},target:'trunk',sources:[],startedAt:1700000000000,phase:'submitted',outcome:'unknown'}
  const rows=[{...endpoint,runAs:'deployer'},endpoint].map((ep,i)=>({
    endpoint:ep,createdAt:1700000000000,record:{...record,id:'record-'+i}
  }))
  const {doc,click}=await desktop(t,async (command,args)=>{
    if(command==='browse')return {path:args.path,entries:[]}
    if(command==='switch_user')return {attempt:'next',home:'/home/deployer',runAs:'deployer'}
    if(command==='list_runs')return rows
    throw Error('Unexpected command '+command)
  })
  const records=()=>[...doc.querySelectorAll('.history-item')]
  await click('History')
  await waitFor(()=>records().length===2)
  assert.deepEqual(records().map(row=>!!row.querySelector('.status-check')),[false,true])
  assert.match(records()[0].textContent,/Switch to deployer/)
  await click('Deployment')
  await click('Switch user')
  await type(doc,accountInput,'deployer')
  await click('Switch')
  await click('History')
  await waitFor(()=>records().length===2)
  assert.deepEqual(records().map(row=>!!row.querySelector('.status-check')),[true,false])
  assert.match(records()[0].querySelector('summary').textContent,/Run as deployer/)
})

function commitPage(id,subject,stats={files:1,additions:1,deletions:0}) {
  return {kind:'commits',more:false,items:[{id,subject,author:'Test Author',date:'2026-01-03T04:05:06Z',...stats}]}
}

test('T03: branch selection reads the correct tip and ignores stale commits without changing deployment inputs',async t=>{
  let pending
  const requests=[]
  const serve=repository(path=>{
    const listing=sample(path)
    listing.branches[0].local='9'.repeat(40)
    return listing
  })
  const {doc,click,button}=await openShop(t,async (command,args)=>{
    if(command==='inspect_branch'){
      const {reference,view}=args
      requests.push(reference)
      if(reference.name==='feature/cart')return new Promise(resolve=>{pending=resolve})
      if(reference.name==='master')throw 'This branch changed. Refresh branches.'
      const response=commitPage(reference.tip,reference.side+' '+reference.name)
      if(view.offset)return commitPage('a'.repeat(40),'Earlier page '+view.offset,{files:0,additions:0,deletions:0})
      return {...response,more:true}
    }
    return serve(command,args)
  })
  await click('Inspect origin/feature/cart')
  assert.match(doc.body.textContent,/Loading commits/)
  assert(button('Add feature/cart').disabled)
  await click('View local commits for main')
  const list=()=>doc.querySelector('.commit-list')
  assert.match(list().textContent,/local main/)
  const totals=()=>[...list().querySelectorAll('.commit-stats > span')].map(item=>item.textContent)
  assert.deepEqual(totals(),['1 file','+1','−0'])
  assert.equal(requests.at(-1).tip,'9'.repeat(40))
  await click('Origin')
  pending(commitPage('4'.repeat(40),'Old result'))
  await delay(20)
  assert.match(list().textContent,/remote main/)
  assert(!doc.body.textContent.includes('Old result'))
  assert.equal(requests.at(-1).tip,'1'.repeat(40))
  await click('Older')
  assert.match(list().textContent,/Earlier page 40/)
  assert.deepEqual(totals(),['0 files','+0','−0'])
  await click('Newer')
  await click('Server local')
  assert.equal(requests.at(-1).side,'local')
  await click('View commits for master')
  assert(!list())
  assert.match(doc.querySelector('.commits [role=alert]').textContent,/Refresh branches/)
  await click('Close commits')
  await select(doc,'Local target','release')
  assert.equal(requests.at(-1).side,'local')
  await click('Add fix/tax')
  assert.equal(requests.at(-1).name,'fix/tax')
  assert.equal(requests.at(-1).side,'remote')
  await type(doc,scriptInput,'/test/run')
  await click('View remote commits for main')
  assert.equal(doc.querySelector('.order strong').textContent,'fix/tax')
  assert.equal(doc.querySelector('[aria-label="Local target"]').value,'release')
  assert.equal(doc.querySelector(scriptInput).value,'/test/run')
  assert(!button('Review changes').disabled)
  await click('Inspect origin/feature/cart')
  await click('Change folder')
  await click('Shop B')
  await click('Select folder')
  pending(commitPage('4'.repeat(40),'Late folder A'))
  await delay(15)
  assert(!doc.querySelector('.commits'))
  assert(!doc.body.textContent.includes('Late folder A'))
  assert(requests.every(item=>item.root==='/home/lab/Shop A'))
})

test('T13: select a commit and each file, discard late patches and show text, binary, size and rename results',async t=>{
  const id='4'.repeat(40)
  const serve=repository(path=>sample(path))
  let resolveSlow
  const calls=[]
  const {doc,click,button}=await openShop(t,async (command,args)=>{
    if(command!=='inspect_branch')return serve(command,args)
    const {reference,view}=args
    assert.equal(reference.tip,id)
    if(view.kind==='commits')return commitPage(id,'Subject <b>text</b>',{files:5,additions:120,deletions:14})
    assert.equal(view.commit,id)
    if(view.kind==='files')return {kind:'files',parents:['a'.repeat(40),'b'.repeat(40)],items:[
      {status:'M',path:'src/a'}, {status:'A',path:'<img> file'}, {status:'R',path:'new',previous:'old'},
      {status:'D',path:'picture'}, {status:'T',path:'large'}
    ]}
    calls.push(view.file)
    assert.deepEqual(Object.keys(view).sort(),['commit','file','kind'])
    if(view.file===0)return new Promise(resolve=>{resolveSlow=resolve})
    if(view.file===1)return {kind:'patch',binary:false,text:'--- a\n+++ b\n@@ -4,2 +4,2 @@\n same\n-old\n+<img src=x>\n@@ -40 +42 @@\n-abc\n+++literal\n'}
    if(view.file===2)return {kind:'patch',binary:false,text:'rename from old\nrename to new\n'}
    if(view.file===3)return {kind:'patch',binary:true,text:''}
    throw 'This diff exceeds 4,000 lines.'
  })
  await click('Inspect origin/feature/cart')
  assert(!doc.querySelector('.commits b'))
  const totals=doc.querySelector('.commit-list .commit-stats')
  assert.deepEqual([...totals.children].map(item=>item.textContent),['5 files','+120','−14'])
  assert.match(button('Show changes for '+id).getAttribute('aria-description'),/5 files.*120 lines added.*14 lines removed/)
  await click('Show changes for '+id)
  assert(doc.querySelector('dialog[open]').textContent.includes(id))
  assert.match(doc.querySelector('.compare-note').textContent,/first parent/)
  assert.equal(doc.querySelector('dialog .commit-stats').textContent,totals.textContent)
  assert.match(doc.querySelector('.patch').textContent,/Loading file diff/)
  await click('Added <img> file')
  resolveSlow({kind:'patch',binary:false,text:'@@ -1 +1 @@\n+wrong file\n'})
  await delay(20)
  assert(!doc.querySelector('dialog img, dialog b'))
  assert(!doc.body.textContent.includes('wrong file'))
  const lines=[...doc.querySelectorAll('.addition')]
  assert.equal(lines[0].querySelector('code').textContent,'+<img src=x>')
  assert.equal(lines[0].querySelectorAll('span')[1].textContent,'5')
  assert.equal(lines[1].querySelectorAll('span')[1].textContent,'42')
  assert.equal(lines[1].querySelector('code').textContent,'+++literal')
  assert.equal(doc.querySelectorAll('.deletion')[1].querySelector('span').textContent,'40')
  await click('Renamed new')
  assert.match(doc.querySelector('.patch').textContent,/old → new/)
  assert.match(doc.querySelector('.diff-note').textContent,/rename from old/)
  await click('Deleted picture')
  assert.match(doc.querySelector('.diff-note').textContent,/Binary file/)
  await click('Type changed large')
  assert.match(doc.querySelector('.patch [role=alert]').textContent,/4,000/)
  assert.deepEqual(calls,[0,1,2,3,4])
  await click('Close')
  assert(button('Show changes for '+id))
  assert(!doc.querySelector('.patch'))
  assert(!doc.querySelector('.order li'))
})

test('T04 T06 T07: drag and drop orders pinned commits, cancel leaves them in place and a new order revokes review',async t=>{
  const serve=repository(path=>({...sample(path),primary:'master'}))
  const reviews=[]
  const revoked=[]
  const {doc,window,click,button}=await openShop(t,async(command,args)=>{
    if(command==='review'){
      reviews.push(args.selection)
      return mockReview(args.selection,String(reviews.length))
    }
    if(command==='cancel_review')return revoked.push(args.id)
    return serve(command,args)
  })
  await select(doc,'Local target','trunk')
  await type(doc,scriptInput,'/test/run')
  const rows=()=>doc.querySelectorAll('.order li')
  const order=()=>[...rows()].map(row=>row.querySelector('strong').textContent)
  const start=['fix/tax','fix/included','feature/cart']
  await click('Add fix/tax')
  assert.equal(rows()[0].dataset.sortable,'false')
  assert.equal(rows()[0].querySelector('.drag-grip').tabIndex,-1)
  await click('Add fix/included')
  await click('Add feature/cart')
  assert([...rows()].every(node=>node.dataset.sortable==='true'))
  assert(!button('Add trunk')&&!button('Add master')&&!button('Add fix/tax'))
  const list=doc.querySelector('.order')
  assert.equal(list.querySelectorAll('button[aria-label^="Move "]').length,0)
  for(const row of rows()) {
    assert.equal(row.querySelectorAll('button').length,2)
    assert(row.querySelector('.branch-link') && row.querySelector('button[aria-label^="Remove "]'))
    assert.equal(row.querySelector('.drag-grip').tabIndex,0)
  }
  await moveGrip(doc,'fix/tax','ArrowUp')
  assert.deepEqual(order(),start)
  await moveGrip(doc,'fix/tax','ArrowDown')
  assert.deepEqual(order(),['fix/included','fix/tax','feature/cart'])
  await moveGrip(doc,'fix/tax','End')
  assert.equal(rows()[2].querySelector('.drag-grip').getAttribute('aria-valuenow'),'3')
  await moveGrip(doc,'fix/tax','Home')
  assert.deepEqual(order(),start)
  list.getBoundingClientRect=()=>({left:0,top:0,right:210,bottom:150})
  window.Element.prototype.setPointerCapture=pointer=>assert.equal(pointer,1)
  for(const row of rows()){
    Object.defineProperties(row,{
      offsetTop:{get:()=>[...rows()].indexOf(row)*50},
      offsetHeight:{value:50}
    })
  }
  let captured
  async function send(type,index,pointerId=1) {
    if(type==='pointerdown')captured=rows()[index].querySelector('.drag-grip')
    const event=new window.PointerEvent(type,{bubbles:true,cancelable:true,button:0,
      clientY:index*50+25,clientX:20,pointerId,isPrimary:true})
    ;(captured??list).dispatchEvent(event)
    await delay(10)
  }
  await send('pointerup',0)
  assert.deepEqual(order(),start)
  for(const abort of ['pointercancel','lostpointercapture','escape','outside']){
    await send('pointerdown',0)
    await send('pointermove',2)
    assert(rows()[2].classList.contains('drop-after'))
    if(abort==='escape')window.dispatchEvent(new window.KeyboardEvent('keydown',{key:'Escape'}))
    if(abort==='outside')await send('pointerup',4)
    if(abort==='pointercancel'||abort==='lostpointercapture')await send(abort,2)
    await send('pointerup',2)
    assert(!doc.querySelector('.moving,.drop-after,.drop-before'))
    assert.deepEqual(order(),start)
  }
  // Short drags can deliver a release at the new row without a separate move event.
  await send('pointerdown',2)
  await send('pointerup',0)
  assert.deepEqual(order(),['feature/cart','fix/tax','fix/included'])
  await send('pointerdown',0)
  await send('pointerup',2)
  assert.deepEqual(order(),start)
  await send('pointerdown',2)
  await send('pointermove',0,2)
  assert(!doc.querySelector('.moving'))
  await send('pointermove',0)
  assert(rows()[0].classList.contains('drop-before'))
  await send('pointerup',0)
  assert.deepEqual(order(),['feature/cart','fix/tax','fix/included'])
  await click('Review changes')
  assert.deepEqual(Array.from(reviews[0].sources,s=>s.commit),['4','5','6'].map(s=>s.repeat(40)))
  assert.equal(reviews[0].base.name,'master')
  assert.equal(reviews[0].target.name,'trunk')
  assert.deepEqual([...doc.querySelectorAll('.review ol strong')].map(el=>el.textContent),order().map(b=>'origin/'+b))
  await send('pointerdown',0)
  await send('pointermove',2)
  await send('pointerup',2)
  assert.deepEqual(revoked,['1'])
  assert(!button('Reset and deploy'))
  assert.deepEqual(order(),start)
  await click('Remove fix/included')
  await moveGrip(doc,'feature/cart','ArrowUp')
  await click('Review changes')
  assert.deepEqual(Array.from(reviews[1].sources,s=>s.name),['feature/cart','fix/tax'])
  await click('Cancel')
  assert.deepEqual(revoked,['1','2'])
})

// JSDOM has no layout engine. Model a bottom dock and its 12px grip so the
// native-view calls can be checked against the actual height set by React.
function terminalLayout(window) {
  const prototype=window.HTMLElement.prototype
  const original=prototype.getBoundingClientRect
  prototype.getBoundingClientRect=function(){
    if(!this.matches('.terminal, .terminal-dock, .workspace-body, [role="separator"]'))return original.call(this)
    if(this.closest('[hidden]'))return new window.DOMRect()
    const dock=this.closest('.terminal-dock')
    const height=dock?.style.height.endsWith('px')?parseFloat(dock.style.height):600
    if(this.matches('.terminal'))return new window.DOMRect(210,720-height+14,750,height-14)
    return new window.DOMRect(210,720-height,750,this.matches('[role="separator"]')?14:height)
  }
  Object.defineProperties(prototype,{
    clientHeight:{get(){return this.getBoundingClientRect().height}},
    clientWidth:{get(){return this.getBoundingClientRect().width}},
  })
}

async function terminalWorkspace(t,onOpen) {
  const events=[]
  let listings=0
  const repos=repository(root=>{listings++;return sample(root)})
  const app=await openShop(t,async(command,args)=>{
    if(command.endsWith('_terminal')){
      events.push([command,args])
      if(command==='open_terminal')return onOpen?.()
      return
    }
    if(command==='list_runs')return []
    return repos(command,args)
  })
  terminalLayout(app.window)
  const calls=command=>events.filter(([name])=>name===command).map(([,args])=>args)
  return {...app,calls,listings:()=>listings}
}

test('T02: hiding and restoring keeps the shell and branch selection until explicit close',async t=>{
  const {doc,window,click,button,calls,listings}=await terminalWorkspace(t)
  await select(doc,'Local target','trunk')
  await click('Add feature/cart')
  await type(doc,scriptInput,'/test/run')
  await click('Open terminal')
  const panel=doc.querySelector('main .terminal')
  const dock=panel.closest('.terminal-dock')
  assert(!dock.hidden && doc.querySelector('.branch-table'))
  assert(button('Switch user').disabled)
  const [open]=calls('open_terminal')
  assert.deepEqual(Object.keys(open).sort(),['attempt','bounds','id'])
  const lastResize=()=>calls('resize_terminal').at(-1)
  await click('Hide terminal')
  assert(dock.hidden && button('Show terminal') && button('Close terminal'))
  assert(button('Switch user').disabled)
  assert(button('Review changes').disabled)
  window.dispatchEvent(new window.Event('resize'))
  assert.equal(lastResize().bounds,null)
  assert.equal(doc.querySelector('[aria-label="Local target"]').value,'trunk')
  assert.equal(doc.querySelector('.order strong').textContent,'feature/cart')
  assert.equal(doc.querySelector(scriptInput).value,'/test/run')
  await click('Show terminal')
  assert(!dock.hidden && panel===doc.querySelector('.terminal'))
  assert.equal(lastResize().bounds.width,750)
  await click('History')
  assert.equal(lastResize().bounds,null)
  await click('Deployment')
  assert.equal(lastResize().bounds.width,750)
  assert.equal(calls('open_terminal').length,1)
  assert.equal(calls('close_terminal').length,0)
  assert(calls('resize_terminal').every(args=>args.id===open.id))
  assert.equal(listings(),1)
  await click('Hide terminal')
  await click('Close terminal')
  await waitFor(()=>listings()===2 && doc.querySelector('.branch-table'))
  assert(!doc.querySelector('.terminal') && !button('Switch user').disabled)
  await waitFor(()=>!button('Review changes').disabled)
  assert.equal(doc.querySelector(scriptInput).value,'/test/run')
  assert.deepEqual(calls('close_terminal').map(args=>args.id),[open.id])
  await click('Open terminal')
  const next=calls('open_terminal')[1]
  assert.notEqual(next.id,open.id)
  await click('Hide terminal')
  await click('Disconnect')
  assert.deepEqual(calls('close_terminal').map(args=>args.id),[open.id,next.id])
  assert(!button('Open terminal') && !doc.querySelector('.terminal'))
})

test('T02: pointer drags and arrow keys resize the same terminal and preserve height when hidden',async t=>{
  const {doc,window,click,calls}=await terminalWorkspace(t)
  await click('Open terminal')
  const grip=doc.querySelector('.terminal-dock [role="separator"]')
  const dock=grip.closest('.terminal-dock')
  let pointer
  grip.setPointerCapture=id=>{pointer=id}
  grip.hasPointerCapture=id=>pointer===id
  grip.releasePointerCapture=()=>{pointer=undefined}
  const drag=async(type,clientY,pointerId=1)=>{
    grip.dispatchEvent(new window.PointerEvent(type,{bubbles:true,cancelable:true,button:0,
      pointerId,clientY,isPrimary:true,pointerType:'mouse'}))
    await delay(10)
  }
  const height=()=>dock.getBoundingClientRect().height
  const resize=async key=>{
    grip.dispatchEvent(new window.KeyboardEvent('keydown',{bubbles:true,key}))
    await delay(10)
  }
  await drag('pointerdown',126)
  assert.equal(pointer,1)
  await drag('pointermove',326,2)
  assert.equal(height(),600)
  await drag('pointermove',326)
  await drag('pointerup',326)
  const reduced=height()
  assert(reduced>300 && reduced<500)
  await drag('pointermove',450)
  assert.equal(height(),reduced)
  window.dispatchEvent(new window.Event('resize'))
  const {bounds}=calls('resize_terminal').at(-1)
  assert.equal(bounds.height,reduced-14)
  assert.equal(bounds.y+bounds.height,720)
  await click('Hide terminal')
  await click('Show terminal')
  assert.equal(height(),reduced)
  assert.equal(calls('resize_terminal').at(-1).bounds.height,reduced-14)
  await resize('ArrowDown')
  assert(height()<reduced)
  await resize('ArrowUp')
  assert.equal(height(),reduced)
  await drag('pointerdown',326)
  await drag('pointercancel',326)
  await drag('pointermove',510)
  assert.equal(height(),reduced)
  await drag('pointerdown',326)
  await drag('pointerup',1500)
  assert.equal(height(),Number(grip.getAttribute('aria-valuemin')))
  await resize('End')
  assert.equal(height(),600)
  grip.dispatchEvent(new window.MouseEvent('dblclick',{bubbles:true}))
  await waitFor(()=>height()===300)
  assert.equal(calls('open_terminal').length,1)
  assert.equal(calls('close_terminal').length,0)
})

test('T02: opening finishes offscreen without restoring a hidden native terminal',async t=>{
  let ready
  const {window,click,calls}=await terminalWorkspace(t,()=>new Promise(resolve=>{ready=resolve}))
  await click('Open terminal')
  await click('History')
  ready()
  await delay(10)
  window.dispatchEvent(new window.Event('resize'))
  assert(calls('resize_terminal').every(args=>args.bounds===null))
  assert.equal(calls('close_terminal').length,0)
  await click('Deployment')
  const restored=calls('resize_terminal').at(-1)
  assert.equal(restored.id,calls('open_terminal')[0].id)
  assert.equal(restored.bounds.width,750)
  assert.equal(calls('open_terminal').length,1)
})

test('T02: refused shells and late terminal openings leave the login intact',async t=>{
  let resolveLate
  const stopped=[]
  const {doc,window,button,click}=await desktop(t,async(command,args)=>{
    if(command==='browse')return {path:args.path,entries:[]}
    if(command==='close_terminal'){stopped.push(args.id);return}
    if(command==='open_terminal'){
      if(!stopped.length)throw 'No interactive shell.'
      return new Promise(resolve=>{resolveLate=resolve})
    }
    throw Error('Unexpected operation '+command)
  })
  terminalLayout(window)
  await click('Open terminal')
  assert.match(doc.querySelector('.terminal [role=alert]').textContent,/No interactive shell/)
  await click('Close terminal')
  await click('Open terminal')
  await click('Close terminal')
  resolveLate()
  await waitFor(()=>stopped.length===3)
  assert.equal(stopped[1],stopped[2])
  assert(button('Select folder') && !button('Switch user').disabled)
})

test('DT-01: first launch requires a project before adding an SSH connection',async t=>{
  const requests=[]
  const {click,doc,button}=await desktop(t,async(command,args)=>{
    requests.push(command)
    assert.equal(args.name,'Commerce')
    return project
  },{connect:false,projects:[],servers:[]})
  await waitFor(()=>button('Add project'))
  assert(!button('Add server') && !button('Open terminal'))
  assert(!doc.querySelector('input,textarea'))
  await click('Add project')
  assert(button('Create project').disabled)
  await type(doc,'dialog input',' Commerce ')
  await click('Create project')
  assert.equal(doc.querySelector('.project-heading h2').textContent,'Commerce')
  assert(button('Add server'))
  assert.deepEqual(requests,['add_project'])
})

test('DT-02: Add server keeps its project and saves trimmed, distinct tags without connecting',async t=>{
  const ops={id:'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb',name:'Operations'}
  const saved=[]
  const {doc,click}=await desktop(t,async(command,args)=>{
    assert.equal(command,'add_server')
    saved.push(args)
    return {...args,id:server.id}
  },{connect:false,projects:[project,ops],servers:[]})
  const section=await waitFor(()=>doc.querySelector('section[aria-label=Operations]'))
  section.querySelector('button').click()
  await waitFor(()=>doc.querySelector('dialog'))
  assert.equal(doc.querySelector('select[aria-label=Project]').value,ops.id)
  await type(doc,'input[aria-label="Server name"]','Gateway')
  await type(doc,'input[aria-label=Host]','127.0.0.1')
  await type(doc,'input[aria-label=Username]','lab')
  await type(doc,'input[aria-label=Tags]',' api , API, Staging ,unused ')
  await click('Remove tag unused')
  await click('Save server')
  assert.equal(saved.length,1)
  assert.equal(saved[0].projectId,ops.id)
  assert.equal(saved[0].profile.authentication,'password')
  assert.deepEqual([...saved[0].tags],['api','Staging'])
  assert.equal(saved[0].profile.tags,undefined)
  assert.match(doc.querySelector('section[aria-label=Operations]').textContent,/Gateway.*Disconnected/)
  assert(!doc.querySelector('section[aria-label=Commerce] .server-item'))
})

test('DT-02: Authentication groups all other SSH methods under Advanced',async t=>{
  const {doc,click}=await desktop(t,()=>assert.fail('Unexpected request'),{connect:false})
  await click('Add server')
  const menu=doc.querySelector('select[aria-label="Authentication"]')
  const advanced=()=>doc.querySelector('select[aria-label="Advanced method"]')
  assert.deepEqual([...menu.options].map(item=>item.text),['Password','Private key','Advanced'])
  assert.equal(menu.value,'password')
  assert(!advanced())
  await select(doc,'Authentication','privateKey')
  assert(doc.querySelector('button[aria-label="Browse for Private key"]'))
  await select(doc,'Authentication','advanced')
  assert.equal(advanced().value,'automatic')
  assert.deepEqual([...advanced().options].map(item=>item.value),[
    'automatic','agent','certificate','keyboardInteractive','multiple','securityKey','smartCard','gssapi','hostBased'
  ])
  await select(doc,'Advanced method','multiple')
  assert.equal(doc.querySelectorAll('.factor').length,2)
  await select(doc,'Authentication','password')
  assert(!advanced() && !doc.querySelector('.factor-order'))
})

test('DT-03: editing an advanced server preserves the selected method when testing and saving',async t=>{
  const profile={...server.profile,authentication:'agent',agentSocket:'/fixture/agent'}
  const tests=[],saves=[]
  const {doc,click}=await desktop(t,(command,args)=>{
    assert.equal(command,'edit_server')
    saves.push(args.profile)
    return {...server,...args}
  },{connect:false,servers:[{...server,profile}],onConnect:args=>tests.push(args.draft.profile)})
  await click('Edit Fixture')
  assert.equal(doc.querySelector('select[aria-label="Authentication"]').value,'advanced')
  assert.equal(doc.querySelector('select[aria-label="Advanced method"]').value,'agent')
  await click('Test connection')
  await waitFor(()=>doc.querySelector('.test-passed'))
  await click('Save server')
  await waitFor(()=>saves.length)
  assert.deepEqual(structuredClone(tests),[profile])
  assert.deepEqual(structuredClone(saves),[profile])
})

test('DT-03: project, text and multi-tag filters combine and clear without selecting a server', async t=>{
  const ops={id:'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb',name:'Operations'}
  const fixture=(name,projectId,tags)=>({id:name,projectId,tags,profile:{...server.profile,name}})
  const servers=[fixture('Shop',project.id,['API','Staging']),fixture('Web',project.id,['Production']),fixture('Worker',ops.id,['api','Production'])]
  const {doc,click,button}=await desktop(t,()=>assert.fail('unexpected server operation'),{connect:false,projects:[project,ops],servers})
  const names=()=>[...doc.querySelectorAll('.server-info strong')].map(field=>field.textContent)
  await waitFor(()=>button('API'))
  assert.deepEqual(names(),['Shop','Web','Worker'])
  assert(!button('api'))
  await click('API')
  assert.deepEqual(names(),['Shop','Worker'])
  await click('Production')
  assert.deepEqual(names(),['Worker'])
  await type(doc,'input[type=search]','LAB@127.0.0.1 operations')
  assert.deepEqual(names(),['Worker'])
  await select(doc,'Filter by project',project.id)
  assert.deepEqual(names(),[])
  assert.match(doc.body.textContent,/No matching servers/)
  await click('Clear filters')
  assert.deepEqual(names(),['Shop','Web','Worker'])
  await select(doc,'Filter by project',ops.id)
  assert.deepEqual(names(),['Worker'])
  assert(button('Remove project Operations').disabled)
  await click('Clear filters')
  await type(doc,'input[type=search]','SHOP')
  assert.deepEqual(names(),['Shop'])
})

test('DT-03: move a saved server, edit its tags, rename and remove the empty project',async t=>{
  const ops={id:'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb',name:'Operations'}
  const saved=[]
  const {doc,click,button}=await desktop(t,async(command,args)=>{
    saved.push(command)
    if (command==='edit_server') {
      assert.equal(args.id,server.id)
      assert.equal(args.projectId,ops.id)
      assert.deepEqual([...args.tags],['db','test'])
      return args
    }
    if(command==='rename_project')return args
    if(command==='remove_project')return
    assert.fail('Unexpected command '+command)
  },{connect:false,projects:[project,ops],servers:[{...server,tags:['app']}]})
  await click('Edit Fixture')
  await select(doc,'Project',ops.id)
  await type(doc,'input[aria-label=Tags]','db, test')
  await click('Save server')
  assert(button('Remove project Operations').disabled)
  assert.equal(doc.querySelector('section[aria-label=Operations] .server-tag').textContent,'db')
  await click('Rename project Commerce')
  await type(doc,'dialog input','Finance')
  await click('Save project')
  await click('Remove project Finance')
  await click('Cancel')
  assert(button('Remove project Finance'))
  await click('Remove project Finance')
  await click('Remove project')
  assert(!button('Remove project Finance'))
  assert(button('Connect Fixture'))
  assert.deepEqual(saved,['edit_server','rename_project','remove_project'])
})

test('DT-01: silent startup and 30-minute checks show Updates only for a newer release',async t=>{
  const installed=JSON.parse(readFileSync('package.json','utf8')).version
  const interval=t.mock.fn()
  const checkUpdate=t.mock.fn(()=>null)
  const {button,click,doc}=await desktop(t,repository(path=>sample(path)),{connect:false,interval,checkUpdate})
  const sidebar=()=>button('Check for updates')
  await waitFor(()=>checkUpdate.mock.callCount()===1)
  assert.equal(interval.mock.callCount(),1)
  const [poll,period]=interval.mock.calls[0].arguments
  assert.equal(period,30*60*1000)
  assert.equal(sidebar().textContent,'v'+installed)
  assert(!sidebar().querySelector('svg'))
  assert(!doc.querySelector('dialog'))

  await click('Connect Fixture')
  checkUpdate.mock.mockImplementationOnce(()=>({version:'0.2.1',size:5242880,manifestHash:'a'.repeat(64)}))
  poll()
  await waitFor(()=>sidebar().querySelector('svg'))
  assert.match(sidebar().textContent,/Updates/)
  assert.equal(sidebar().querySelector('span').textContent,'v'+installed)
  assert(sidebar().disabled)
  assert(!doc.querySelector('dialog'))
  await click('Disconnect')
  poll()
  await waitFor(()=>!sidebar().querySelector('svg'))
  assert.equal(sidebar().textContent,'v'+installed)
  assert(!doc.querySelector('dialog'))
  assert.equal(checkUpdate.mock.callCount(),3)
  assert.equal(interval.mock.callCount(),1)
})

test('DT-01: a manual check shares the startup request and installation needs confirmation', async t=>{
  const offer={version:'0.2.1',size:5242880,manifestHash:'a'.repeat(64)}
  const actions=[]
  const startup=Promise.withResolvers()
  const checkUpdate=()=>{
    actions.push('check_app_update')
    return startup.promise
  }
  const {click,button,doc}=await desktop(t,async (command,args)=>{
    actions.push(command)
    if(command==='install_app_update') {
      assert.deepEqual(JSON.parse(JSON.stringify(args.offer)),offer)
      throw 'The signature or version is invalid.'
    }
    if(command==='browse')return {path:'/home/lab',entries:[]}
    throw Error(command)
  },{connect:false,checkUpdate})
  await waitFor(()=>button('Connect Fixture'))
  assert.deepEqual(actions,['check_app_update'])
  const installed=JSON.parse(readFileSync('package.json','utf8')).version
  assert(button('Check for updates').textContent.includes('v'+installed))
  await click('Check for updates')
  const dialog=()=>doc.querySelector('dialog[aria-label="Stage Tower updates"]')
  assert.match(dialog().textContent,/Checking GitHub/)
  startup.resolve(offer)
  await waitFor(()=>button('Install and restart'))
  assert.match(dialog().textContent,/0\.2\.1.*5\.0 MB/)
  await click('Later')
  assert(!dialog())
  assert(button('Check for updates').querySelector('svg'))
  assert.deepEqual(actions,['check_app_update'])
  await click('Check for updates')
  await click('Install and restart')
  assert.match(dialog().querySelector('[role=alert]').textContent,/signature/)
  assert(!button('Install and restart'))
  await click('Done')
  assert.deepEqual(actions,['check_app_update','check_app_update','install_app_update'])
  await click('Connect Fixture')
  assert(button('Check for updates').disabled)
  await click('Disconnect')
  assert(!button('Check for updates').disabled)
})

test('DT-01: startup failure is silent and manual checks can retry',async t=>{
  let complete
  let attempts=0
  const checkUpdate=async ()=>{
    attempts++
    if(attempts<=2)throw 'Check your network connection.'
    return new Promise(resolve=>{complete=resolve})
  }
  const {click,button,doc}=await desktop(t,async()=>assert.fail('Unexpected request'),{connect:false,checkUpdate})
  await waitFor(()=>attempts===1 && button('Connect Fixture'))
  assert(!doc.querySelector('dialog'))
  assert(!button('Check for updates').querySelector('svg'))
  await click('Check for updates')
  assert.match(doc.querySelector('dialog [role=alert]').textContent,/network connection/)
  await click('Try again')
  assert(button('Close').disabled)
  assert.match(doc.querySelector('dialog [role=status]').textContent,/Checking/)
  complete(null)
  await waitFor(()=>button('Done'))
  assert.match(doc.querySelector('dialog [role=status]').textContent,/No newer release/)
  assert(!button('Install and restart'))
  await click('Done')
  assert.equal(attempts,3)
})

test('DT-01: project and SSH select fields match text inputs and keep the native menu',async t=>{
  const {click,doc,window,button}=await desktop(t,async()=>assert.fail('Unexpected request'),{connect:false})
  const style=doc.createElement('style')
  style.textContent=readFileSync('dist'+html.match(/href="(\/assets\/[^"]+\.css)"/)[1],'utf8')
  doc.head.append(style)
  await waitFor(()=>button('Add server'))
  const compare=(menu,field)=>{
    const select=window.getComputedStyle(menu)
    const input=window.getComputedStyle(field)
    assert.equal(menu.tagName,'SELECT')
    assert.equal(select.height,'39px')
    assert.equal(select.appearance,'none')
    for(const key of ['height','fontSize','fontWeight','lineHeight','borderRadius','borderTop','paddingTop','backgroundColor'])
      assert.equal(select[key],input[key],key)
    assert.equal(select.paddingRight,'36px')
  }
  compare(doc.querySelector('.server-filters select'),doc.querySelector('.server-filters input'))
  await click('Add server')
  const menus=[...doc.querySelectorAll('dialog select')]
  assert(menus.length>=2)
  for(const menu of menus)compare(menu,doc.querySelector('input[aria-label="Server name"]'))
})

test('T02: reconnect revalidates the last selected root and falls back when it moved',async t=>{
  let remembered=null
  let moved=false
  const visited=[]
  const prefs=(command,{path})=>{
    if(command==='last_folder')return remembered
    remembered=path
  }
  const backend=repository(path=>{visited.push(path); return sample(path)})
  const {click,doc,button}=await desktop(t,(command,args)=>{
    if(moved && command==='resolve_folder')return {root:'/home/lab',selected:args.path}
    return backend(command,args)
  },{preferences:prefs})
  await click('Shop B')
  assert.equal(remembered,null)
  await click('Select folder')
  assert.equal(remembered,'/home/lab/Shop B')
  await click('Disconnect')
  await click('Connect Fixture')
  await waitFor(()=>doc.querySelector('.branch-table'))
  assert.deepEqual(visited,[remembered,remembered])
  await click('Disconnect')
  moved=true
  await click('Connect Fixture')
  await waitFor(()=>button('Select folder')?.disabled===false)
  assert.match(doc.body.textContent,/repository root changed/)
  assert(!button('Review changes'))
  assert.equal(visited.length,2)
})

test('T04 T07: reconnect restores repository choices against fresh branches and clears merge sources',async t=>{
  let lastFolder, saved, choices={}, deleted=false
  const serve=repository(path=>({
    ...sample(path,deleted?['main','feature/cart']:undefined),saved,defaults:{...choices}
  }))
  const {click,doc,button}=await desktop(t,(command,args)=>{
    if(command==='save_base'){saved=args.base;return}
    return serve(command,args)
  },{preferences:(command,args)=>{
    if(command==='last_folder')return lastFolder
    if(command==='remember_folder')lastFolder=args.path
    if(command==='remember_choice')Object.assign(choices,args.choice)
  }})
  const reconnect=async()=>{
    await click('Disconnect')
    await click('Connect Fixture')
    await waitFor(()=>doc.querySelector('.branch-table'))
  }
  const value=label=>doc.querySelector('[aria-label="'+label+'"]').value
  await click('Shop A')
  await click('Select folder')
  await select(doc,'Remote base','master')
  await select(doc,'Local target','trunk')
  await type(doc,'input[aria-label="Update script"]','/ops/update shop')
  await click('Add feature/cart')
  await reconnect()
  assert.equal(value('Remote base'),'master')
  assert.equal(value('Local target'),'trunk')
  assert.equal(value('Update script'),'/ops/update shop')
  assert.equal(doc.querySelectorAll('.order strong').length,0)
  assert(button('Review changes').disabled)
  deleted=true
  await reconnect()
  assert.equal(value('Remote base'),'')
  assert.equal(value('Local target'),'')
  assert.equal(value('Update script'),'/ops/update shop')
  await type(doc,'input[aria-label="Update script"]','')
  await reconnect()
  assert.equal(value('Update script'),'')
})
