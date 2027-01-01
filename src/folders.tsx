import { useEffect, useRef, useState } from 'react'
import { ArrowUp, ChevronRight, Folder, GitBranch, House, LoaderCircle } from 'lucide-react'
import { invoke } from '@tauri-apps/api/core'
import { Modal } from './servers'

type FolderEntry = {name:string;repository:'checkout'|'bare'|null}
type Listing = {path:string;entries:FolderEntry[]}
const repositoryHints = {checkout:'Git working folder',bare:'Bare Git repository'}
type Selection = {selected:string;root:string}

export function FolderPicker({home,attempt,choose}: {home:string;attempt:string;choose:(path:string)=>void}) {
  const [listing, setListing] = useState<Listing>()
  const [address,setAddress] = useState(home)
  const [error,setError] = useState('')
  const [suggestion,setSuggestion] = useState<Selection>()
  const [busy,setBusy] = useState(true)
  const request = useRef(0)
  const path = listing?.path ?? home
  const parts = path.split('/').filter(Boolean)
  async function load(value:string,select=false) {
    const id = ++request.current
    setSuggestion(undefined)
    setBusy(true)
    setError('')
    try {
      if (select) {
        const repo = await invoke<Selection>('resolve_folder',{attempt,path:value})
        if (id !== request.current) return
        if (repo.selected !== repo.root) return setSuggestion(repo)
        return choose(repo.root)
      }
      const result=await invoke<Listing>('browse',{attempt,path:value})
      if (id !== request.current) return
      setListing(result)
      setAddress(result.path)
    } catch (reason) {
      if (id === request.current) setError(String(reason))
    } finally {
      if (id === request.current) setBusy(false)
    }
  }
  useEffect(()=>{
    void load(home)
    return ()=>{request.current++}
  },[attempt,home])
  return <section className="panel picker">
    <header><h2>Choose a server folder</h2><p>Open a folder, then select it to load its Git branches.</p></header>
    <form className="actions" onSubmit={event=>{event.preventDefault();void load(address)}}>
      <button type="button" title="Home" aria-label="Home folder" onClick={()=>void load(home)}><House/></button>
      <button type="button" title="Parent folder" aria-label="Parent folder" disabled={!parts.length} onClick={()=>void load('/'+parts.slice(0,-1).join('/'))}><ArrowUp/></button>
      <input aria-label="Absolute server folder" value={address} spellCheck={false} required onChange={e=>setAddress(e.target.value)}/>
      <button type="submit">Go</button>
    </form>
    <div className="crumbs" aria-label="Folder path">
      <button onClick={()=>void load('/')}>/</button>
      {parts.map((part,i)=><span key={i}><ChevronRight/><button onClick={()=>void load('/'+parts.slice(0,i+1).join('/'))}>{part}</button></span>)}
    </div>
    {error && <p role="alert">{error}</p>}
    <div className="folder-list" aria-busy={busy}>
      {busy && <p className="loading" role="status"><LoaderCircle/>Reading server folder…</p>}
      {!busy && listing?.entries.length===0 && <p className="loading">No subfolders</p>}
      {!busy && listing?.entries.map(({name,repository})=>{
        const hint=repository && repositoryHints[repository]
        return <button key={name} title={hint ?? undefined} aria-label={hint ? name+', '+hint : name}
          onClick={()=>void load((path==='/'?'':path)+'/'+name)}>
          <Folder strokeWidth={1} nonScalingStroke aria-hidden="true">
            {hint && <GitBranch x={5} y={6} size={14} strokeWidth={3}/>}
          </Folder>
          <span className="folder-name grow">{name}</span><ChevronRight/>
        </button>
      })}
    </div>
    <footer className="spread">
      <code className="grow">{path}</code>
      <button className="primary" disabled={busy || !listing || address!==path} onClick={()=>void load(path,true)}>Select folder</button>
    </footer>
    {suggestion && <Modal title="Use the repository root?" close={()=>setSuggestion(undefined)}>
      <p>The selected folder is inside this repository. The deployment will use the whole checkout.</p>
      <code className="path-block">{suggestion.root}</code>
      <footer><button onClick={()=>setSuggestion(undefined)}>Cancel</button><button className="primary" onClick={()=>choose(suggestion.root)}>Use repository root</button></footer>
    </Modal>}
  </section>
}
