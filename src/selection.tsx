import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Plus } from 'lucide-react'
import { SourceOrder } from './merge-order'
import { ReviewButton, type Review } from './review'
import { Commits, type Focus, type Inspect } from './commits'
import type { Connected } from './connection'
import type { Branch, Listing } from './branches'

type SelectionProps={
  listing:Listing;session:Connected;start:(review:Review)=>void
  inspect:Inspect;focus?:Focus;dismiss:()=>void
}
const pin=(branch:Branch)=>({name:branch.name,commit:branch.remote!})
const primaryNames=['main','master','trunk']
const short=(value?:string|null)=>value?.slice(0,10)??'—'

export function Selection({listing,session,start,inspect,focus,dismiss}:SelectionProps) {
  const {attempt}=session
  const [script,setScript]=useState(listing.defaults?.script??'')
  const {branches,root,primary}=listing
  const [saved,setSaved]=useState(listing.saved??null)
  const [saving,setSaving]=useState(false)
  const [error,setError]=useState('')
  const [target,setTarget]=useState(()=>branches.find(item=>item.name===listing.defaults?.target)?.name??'')
  const [sources,setSources]=useState<Branch[]>([])
  const [search,setSearch]=useState('')
  const bases=branches.filter(item=>item.remote && primaryNames.includes(item.name))
  const base=bases.find(item=>item.name===(saved??primary))
  const targetBranch=branches.find(item=>item.name===target)
  const chosen=new Set([target,base?.name,...sources.map(item=>item.name)])
  const available=branches.filter(item=>item.remote && !chosen.has(item.name)
    && item.name.toLowerCase().includes(search.trim().toLowerCase()))

  async function chooseBase(value:string|null) {
    setSaving(true)
    setError('')
    const branch=bases.find(item=>item.name===(value??primary))
    if(branch)inspect(branch,'remote')
    try {
      await invoke('save_base',{attempt,path:root,base:value})
      setSaved(value)
      setSources(items=>items.filter(item=>item.name!==(value??primary)))
    } catch(reason) {setError(String(reason))}
    finally {setSaving(false)}
  }
  function remember(choice:{target:string}|{script:string}) {
    void invoke('remember_choice',{attempt,path:root,choice})
      .catch(reason=>setError('Could not save the workspace preference. '+String(reason)))
  }
  function chooseScript(value:string) {
    setScript(value)
    remember({script:value.startsWith('/')?value:''})
  }
  function chooseTarget(name:string) {
    remember({target:name})
    setSources(items=>items.filter(item=>item.name!==name))
    setTarget(name)
    const branch=branches.find(item=>item.name===name)
    if(branch)inspect(branch,branch.local?'local':'remote')
    if(!branch)dismiss()
  }

  const request=!saving && base && targetBranch && sources.length && script.startsWith('/')
    ? {root,origin:listing.origin,base:pin(base),target:targetBranch,sources:sources.map(pin),script}
    : null

  return <section className="panel selection">
    <div className="branch-grid">
      <div>
        <label>Remote base
          <select aria-label="Remote base" disabled={!bases.length || saving} value={base?.name??''} onChange={event=>chooseBase(event.target.value)}>
            <option value="" disabled>Choose a primary branch</option>
            {bases.map(item=><option key={item.name} value={item.name}>origin/{item.name} · {short(item.remote)}</option>)}
          </select>
        </label>
        <p className="hint">
          {!bases.length ? 'Origin needs main, master or trunk.' : !base ? 'Select a primary branch for this folder.' : saved ? 'Saved for this folder.' : 'Suggested by origin.'}
          {saved && <button className="link" disabled={saving} onClick={()=>chooseBase(null)}>Use default</button>}
        </p>
      </div>
      <div>
        <label>Local target
          <select aria-label="Local target" value={target} onChange={event=>chooseTarget(event.target.value)}>
            <option value="">Choose a branch to check out</option>
            {branches.map(item=><option value={item.name} key={item.name}>{item.name} · {item.local?short(item.local):'Create local'}</option>)}
          </select>
        </label>
        <p className="hint">{targetBranch && base ? <>{targetBranch.local?'Reset':'Create'} <strong>{target}</strong> at origin/{base.name} · {short(base.remote)}</> : 'The target will start at the remote base.'}</p>
      </div>
    </div>
    {error && <p role="alert">{error}</p>}
    <div className="branch-grid">
      <section>
        <label>Remote sources
          <input type="search" placeholder="Search origin branches" value={search} onChange={event=>setSearch(event.target.value)}/>
        </label>
        <div className="source-list">
          {available.map(item=><div className="source-row" key={item.name}>
            <button className="grow" aria-label={'Inspect origin/'+item.name} aria-pressed={focus?.branch===item && focus.side==='remote'}
              title="View commits" onClick={()=>inspect(item,'remote')}>
              <span className={/^(feature|fix)\//.test(item.name)?'grow priority':'grow'}>{item.name}</span><code>{short(item.remote)}</code>
            </button>
            <button className="icon" aria-label={'Add '+item.name} title="Add to merge order" disabled={!target || !base || saving}
              onClick={()=>{setSources(items=>items.concat(item)); inspect(item,'remote')}}><Plus/></button>
          </div>)}
          {!available.length && <p className="hint">No matching branches.</p>}
        </div>
      </section>
      <SourceOrder sources={sources} change={setSources} inspect={inspect}/>
    </div>
    {focus && <Commits attempt={attempt} root={root} focus={focus} inspect={inspect} close={dismiss}/>}
    <div className="script-row">
      <label>Update script on the server
        <input aria-label="Update script" spellCheck={false} placeholder="/opt/scripts/update" value={script} onChange={event=>chooseScript(event.target.value)}/>
      </label>
      <ReviewButton key={JSON.stringify(request)} selection={request} session={session} start={start}/>
    </div>
  </section>
}
