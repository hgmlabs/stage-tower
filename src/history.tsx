import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { ChevronDown, Clock3, RefreshCw } from 'lucide-react'
import { Result, type Receipt } from './run'
import { finished, StatusCheck } from './recovery'
import type { Connected } from './connection'

type Entry={
  endpoint:{server:string;username:string;host:string;port:number;runAs?:string|null}
  createdAt:number;inspectedAt:number|null;record:Receipt
}

function Time({value}:{value:number}) {
  const date=new Date(value)
  return <time dateTime={date.toISOString()} title={date.toISOString()}>{date.toLocaleString(undefined,{hour12:false})}</time>
}

function HistoryItem({entry,session,refresh}:{entry:Entry;session?:Connected;refresh:()=>void}) {
  const {endpoint,record,createdAt,inspectedAt}=entry
  const {base,target,sources,old,startedAt,finishedAt,scriptStartedAt,scriptEndedAt}=record
  const same=session && session.server.id===endpoint.server && session.server.profile.host===endpoint.host &&
    session.server.profile.username===endpoint.username && session.server.profile.port===endpoint.port &&
    (session.runAs??null)===(endpoint.runAs??null)
  const known=finished(record)
  const outcome=known?record.outcome:'unknown'
  return <details className="panel history-item">
    <summary>
      <span className={'badge '+outcome}>{outcome==='unknown'?'Unknown':outcome==='succeeded'?'Succeeded':'Failed'}</span>
      <div className="grow">
        <h3>{record.root}</h3>
        <p>{endpoint.username}@{endpoint.host} · Port {endpoint.port}{endpoint.runAs && <> · Run as <strong>{endpoint.runAs}</strong></>} · origin/{base.name} → {target}</p>
      </div>
      <Time value={createdAt}/><ChevronDown/>
    </summary>
    <div className="history-body">
      <dl>
        <dt>Run as</dt><dd>{endpoint.runAs??endpoint.username}{endpoint.runAs?' · sudo':' · SSH user'}</dd>
        <dt>Run ID</dt><dd><code>{record.id}</code></dd>
        <dt>{record.phase==='submitted'?'Submitted':'Started'}</dt><dd><Time value={startedAt}/></dd>
        {finishedAt && <><dt>Finished</dt><dd><Time value={finishedAt}/> · {Math.max(0,finishedAt-startedAt)/1000} s</dd></>}
        <dt>Remote base</dt><dd>origin/{base.name} · <code>{base.commit}</code></dd>
        <dt>Previous {target}</dt><dd><code>{old??'New branch'}</code></dd>
        {sources.map((source,index)=><div className="source-pair" key={source.name}>
          <dt>Source {index+1}</dt><dd>{source.name} · <code>{source.commit}</code></dd>
        </div>)}
        {scriptStartedAt && <><dt>Script started</dt><dd><Time value={scriptStartedAt}/></dd></>}
        {scriptEndedAt && <><dt>Script ended</dt><dd><Time value={scriptEndedAt}/></dd></>}
        {inspectedAt && <><dt>Inspected</dt><dd><Time value={inspectedAt}/> · Final outcome unknown</dd></>}
      </dl>
      {known?<Result record={record}/>:<>
        <p className="caution">{inspectedAt?'Operator inspection recorded. The outcome remains unknown.':
          'Final status is missing. Check the server before another run. The app will not repeat the script.'}</p>
        <p>Last report · Git {record.git} · Script {record.script}</p>
      </>}
      {same?<StatusCheck attempt={session.attempt} id={record.id} resolved={refresh} inspected={!known&&!inspectedAt?refresh:undefined}/>
        : !known&&!inspectedAt && <p className="hint">Connect to this saved server as {endpoint.username}. {endpoint.runAs && <>Switch to <strong>{endpoint.runAs}</strong>. </>}Return here to check this run.</p>}
    </div>
  </details>
}

export function History({session}:{session?:Connected}) {
  const [entries,setEntries]=useState<Entry[]>()
  const [error,setError]=useState('')
  const [revision,setRevision]=useState(0)
  const refresh=()=>setRevision(value=>value+1)
  useEffect(()=>{
    let active=true
    setError('')
    invoke<Entry[]>('list_runs').then(items=>{if(active)setEntries(items)})
      .catch(reason=>{if(active)setError(String(reason))})
    return ()=>{active=false}
  },[revision])
  return <>
    <header className="page-heading">
      <div><h1>History</h1><p>Run records saved on this Mac. Times use your local time zone.</p></div>
      <button onClick={refresh}><RefreshCw/>Reload history</button>
    </header>
    {error && <p role="alert">{error}</p>}
    {entries?.length===0 && <section className="empty">
      <div className="illustration"><Clock3 size={32}/></div>
      <h2>No deployments yet</h2><p>Confirmed runs will appear here.</p>
    </section>}
    <div className="history-list">{entries?.map(item=><HistoryItem key={item.record.id} entry={item} session={session} refresh={refresh}/>)}</div>
  </>
}
