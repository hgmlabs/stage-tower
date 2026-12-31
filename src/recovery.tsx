import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Modal } from './servers'
import { RefreshCw } from 'lucide-react'
import type { Receipt } from './run'

export type Inspection = {record:Receipt|null;locked:boolean;active:string|null;branch:string|null;head:string;dirty:boolean}
export const finished=(record?:Receipt|null)=>record?.outcome==='succeeded'||record?.outcome==='failed'

export function StatusCheck({attempt,id,resolved,inspected}:{attempt:string;id:string;resolved?:(record:Receipt)=>void;inspected?:()=>void}) {
  const [confirm,setConfirm]=useState(false)
  const [status,setStatus]=useState<Inspection>()
  const [busy,setBusy]=useState(false)
  const [error,setError]=useState('')
  async function inspect() {
    if(busy)return
    setBusy(true)
    setError('')
    try {
      const reply=await invoke<Inspection>('run_status',{attempt,id})
      if(reply.record && reply.record.id!==id)throw Error('Run ID mismatch. Inspect the server record.')
      setStatus(reply)
      if(reply.record && finished(reply.record))resolved?.(reply.record)
    }catch(reason){setError(String(reason))}
    finally{setBusy(false)}
  }
  async function acknowledge() {
    if(!status || busy)return
    setBusy(true)
    const {head,branch,dirty}=status
    try{
      await invoke('acknowledge_run',{attempt,confirmation:{id,head,branch,dirty}})
      setStatus(undefined)
      inspected?.()
    }catch(reason){setError(String(reason))}
    finally{setBusy(false);setConfirm(false)}
  }
  const record=status?.record
  return <div className="status-check">
    <button disabled={busy} onClick={inspect}><RefreshCw/>{busy?'Checking…':'Check server status'}</button>
    {error && <p role="alert">{error}</p>}
    {status && <>
      <p>{status.locked?'Repository locked':'Repository idle'} · {status.branch??'Detached HEAD'} · {status.dirty?'Local edits':'Clean'} <code>{status.head}</code></p>
      {status.active && <p>Active marker · <code>{status.active}</code></p>}
      {finished(record) ? <p>Server result · <strong>{record!.outcome}</strong> · Git {record!.git} · Script {record!.script}</p>
        : <p className="caution">Outcome unknown. {status.locked?'Wait for the active run, then check again.':'Inspect the server record and service before any new run.'}</p>}
      {inspected && !finished(record) && !status.locked && (!status.active || status.active===id) &&
        <button disabled={busy} onClick={()=>setConfirm(true)}>Record manual inspection</button>}
      {confirm && <Modal title="Have you checked this run?" close={()=>setConfirm(false)}>
        <p>Confirm only after checking the server files, Git state, service and script processes. This clears the block on new runs. It cannot establish the outcome or reverse an earlier action.</p>
        <code className="path-block">{id}</code>
        <footer><button onClick={()=>setConfirm(false)}>Cancel</button><button disabled={busy} onClick={acknowledge} className="danger">I inspected this run</button></footer>
      </Modal>}
    </>}
  </div>
}

export function Unresolved({attempt}:{attempt:string}) {
  const [records,setRecords]=useState<Receipt[]>([])
  const [error,setError]=useState('')
  useEffect(()=>{
    let active=true
    invoke<{record:Receipt}[]>('unresolved_runs',{attempt})
      .then(entries=>{if(active)setRecords(entries.map(item=>item.record))})
      .catch(reason=>{if(active)setError(String(reason))})
    return ()=>{active=false}
  },[attempt])
  if(error)return <p role="alert">{error}</p>
  return <>{records.map(record=><section className="panel recovery" key={record.id}>
    <h3>Previous run · {finished(record)?record.outcome:'Outcome unknown'}</h3>
    <p>{record.root} · {record.target}</p><code>{record.id}</code>
    <StatusCheck attempt={attempt} id={record.id} resolved={result=>setRecords(items=>items.map(item=>item.id===result.id?result:item))}/>
  </section>)}</>
}
