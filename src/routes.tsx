import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { ArrowUp, ArrowDown, X } from 'lucide-react'
import type { Profile, Server } from './servers'

export function RouteFields({profile,change,choices}: {profile:Profile;change:(p:Partial<Profile>)=>void;choices:Server[]}) {
  const [error,setError]=useState('')
  const route=profile.jumpHosts ?? []
  const available=choices.filter(s=>!s.profile.jumpHosts?.length && !route.includes(s.id))
  async function readAlias() {
    setError('')
    try {
      const resolved=await invoke<Profile | null>('import_alias',{alias:profile.alias})
      if (resolved) change(resolved)
    } catch (reason) {setError(String(reason))}
  }
  function move(i:number,offset:number) {
    const next=route.slice()
    next.splice(i+offset,0,...next.splice(i,1))
    change({jumpHosts:next})
  }
  return <details className="advanced" open={route.length>0 || !!profile.alias}>
    <summary>SSH alias and jump hosts{route.length ? ' ('+route.length+')' : ''}</summary>
    <div className="file-input">
      <label>Host alias<input value={profile.alias ?? ''} placeholder="staging" onChange={e=>change({alias:e.target.value || null})}/></label>
      <button type="button" disabled={!profile.alias} onClick={()=>void readAlias()}>Import from file…</button>
    </div>
    <p className="hint">Import a named Host block to fill the form. Check the host, user and port before saving.</p>
    {error && <p role="alert">{error}</p>}
    {route.map((id,i)=><div className="actions" key={id}>
      <span className="grow">{i+1}. {choices.find(s=>s.id===id)?.profile.name}</span>
      <button type="button" className="icon" disabled={i===0} aria-label="Move hop up" onClick={()=>move(i,-1)}><ArrowUp/></button>
      <button type="button" className="icon" disabled={i===route.length-1} aria-label="Move hop down" onClick={()=>move(i,1)}><ArrowDown/></button>
      <button type="button" className="icon" aria-label="Remove hop" onClick={()=>change({jumpHosts:route.filter(value=>value!==id)})}><X/></button>
    </div>)}
    <label>Add jump host<select value="" disabled={!available.length || route.length>=8} onChange={e=>change({jumpHosts:[...route,e.target.value]})}>
      <option value="" disabled>{available.length?'Choose a saved server':'Save a direct connection first'}</option>
      {available.map(item=><option key={item.id} value={item.id}>{item.profile.name} · {item.profile.username}@{item.profile.host}</option>)}
    </select></label>
  </details>
}
