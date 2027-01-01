import type { Connected } from './connection'
import { RunPanel, useRun } from './run'
import { Selection } from './selection'
import type { Focus, Inspect } from './commits'
import type { Review } from './review'
import { useEffect, useLayoutEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { FolderGit2, RefreshCw, LoaderCircle } from 'lucide-react'

export type Branch = {name:string;local:string|null;remote:string|null}
export type Listing = {root:string;origin:string;head:string;current:string|null;primary:string|null;saved:string|null;defaults:{target:string;script:string};branches:Branch[]}

function BranchPanel({listing,session,start}:{listing:Listing;session:Connected;start:(review:Review)=>void}) {
  const [focus,setFocus]=useState<Focus>()
  const inspect:Inspect=(branch,side=branch.remote?'remote':'local')=>setFocus({branch,side})
  return <>
    <Selection listing={listing} session={session} start={start} inspect={inspect} focus={focus} dismiss={()=>setFocus(undefined)}/>
    <BranchTable listing={listing} inspect={inspect}/>
  </>
}

function BranchTable({listing,inspect}: {listing:Listing;inspect:Inspect}) {
  return <div className="panel branch-table">
    <div className="spread">
      <h3>Branches ({listing.branches.length})</h3>
      <p className="hint">Current · <strong>{listing.current ?? 'Detached HEAD'}</strong> <code>{listing.head?.slice(0,10)}</code></p>
    </div>
    <table><thead><tr><th>Branch</th><th>Server local</th><th>Remote · origin</th></tr></thead>
      <tbody>{listing.branches.map(item=><tr key={item.name}>
        <td><button className="branch-link" aria-label={'View commits for '+item.name} onClick={()=>inspect(item)}>
          <code>{item.name}</code></button>{listing.current===item.name && <span className="current-label">Current</span>}</td>
        {(['local','remote'] as const).map(side=><td key={side}>{item[side]
          ? <button className="branch-link" aria-label={'View '+side+' commits for '+item.name} title={item[side]} onClick={()=>inspect(item,side)}>
            <code>{item[side].slice(0,10)}</code></button>
          : '—'}</td>)}
      </tr>)}</tbody>
    </table>
  </div>
}

type RepositoryProps = {
  root:string; session:Connected; change:()=>void; onRunning:(running:boolean)=>void; terminalRevision:number
}

export function RepositoryView({root,session,change,onRunning,terminalRevision}:RepositoryProps) {
  const {attempt}=session
  const execution=useRun(attempt)
  const running=!!execution.run && !execution.run.record && !execution.run.error
  useLayoutEffect(()=>{onRunning(running)},[running,onRunning])
  const [snapshot,setSnapshot] = useState<{listing:Listing; checked:number; key:number}>()
  const listing=snapshot?.checked===terminalRevision ? snapshot.listing : undefined
  const [revision,setRevision]=useState(0)
  const [error,setError]=useState('')
  function refresh() {
    execution.clear()
    setSnapshot(undefined)
    setError('')
    setRevision(current=>current+1)
  }
  useEffect(()=>{
    let current=true
    setError('')
    invoke<Listing>('branches',{attempt,path:root}).then(value=>{
      if (!current) return
      if (value.root!==root) throw new Error('The selected folder changed. Choose it again.')
      // Closing a shell must recheck the checkout. Keep the form only when
      // its references, origin and saved base are all still identical.
      setSnapshot(old=>old && JSON.stringify({...old.listing,defaults:value.defaults})===JSON.stringify(value)
        ? {...old,checked:terminalRevision}
        : {listing:value,checked:terminalRevision,key:terminalRevision})
    }).catch(reason=>{if (current) {setSnapshot(undefined); setError(String(reason))}})
    return ()=>{current=false}
  },[root,attempt,revision,terminalRevision])
  if(execution.run)return <RunPanel run={execution.run} attempt={attempt} resolved={execution.resolved} refresh={refresh} change={change}/>
  return <>
    <section className="panel selected-folder">
      <FolderGit2/><div className="grow"><h3>{root}</h3>{listing && <p className="hint">origin · {listing.origin}</p>}</div>
      <button disabled={!listing && !error} onClick={refresh} title="Fetch and prune origin"><RefreshCw/>Refresh</button>
      <button onClick={change}>Change folder</button>
    </section>
    {error && <p role="alert">{error}</p>}
    {!error && !listing && <p className="loading" role="status"><LoaderCircle/>Fetching branches from origin…</p>}
    {snapshot && <div className="branch-panels" hidden={!listing}>
      <BranchPanel key={snapshot.key} listing={snapshot.listing} session={session} start={execution.start}/>
    </div>}
  </>
}
