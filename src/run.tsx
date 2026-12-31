import { useRef, useState } from 'react'
import { StatusCheck } from './recovery'
import { Progress, type Event } from './progress'
import { Channel, invoke } from '@tauri-apps/api/core'
import { CheckCircle2, CircleAlert, LoaderCircle } from 'lucide-react'
import type { Pin, Review } from './review'

type Merge = Pin & {branch:string;before:string;after:string|null;outcome:string;conflicts:string[]}
export type Receipt={
  id:string;root:string;repository:string;base:Pin;target:string;sources:Pin[];old:string|null
  current:string|null;finalCommit:string|null;gitCommit:string|null;checkout:{branch:string;commit:string}|null
  startedAt:number;finishedAt:number|null;outcome:'running'|'succeeded'|'failed'|'unknown'
  manual:boolean;phase:string;git:string;script:string;reason:string|null;exitCode:number|null;backup:string|null
  merges:Merge[];steps:{name:string;at:number}[];scriptStartedAt:number|null;scriptEndedAt:number|null
}

type Run={review:Review;record?:Receipt;error?:string;events:Event[]}

export function useRun(attempt:string) {
  const [run,setRun]=useState<Run>()
  const submitted=useRef(false)
  async function start(review:Review) {
    if(submitted.current)return
    submitted.current=true
    setRun({review,events:[]})
    let last=0
    function receive(event:Event) {
      if(event.id!==review.id || event.sequence!==last+1)return
      last=event.sequence
      setRun(previous=>previous?.review.id===review.id
        ? {...previous,events:[...previous.events.slice(-99),event]}:previous)
    }
    try{
      const progress=new Channel<Event>(receive)
      const record=await invoke<Receipt>('deploy',{attempt,id:review.id,progress})
      setRun(previous=>previous && {...previous,record})
    }catch(reason){
      setRun(previous=>previous && {...previous,error:String(reason)})
    }
  }
  function clear() {submitted.current=false;setRun(undefined)}
  function resolved(record:Receipt) {
    setRun(previous=>previous?.review.id===record.id?{...previous,record,error:undefined}:previous)
  }
  return {run,start,clear,resolved}
}

export function Result({record}:{record:Receipt}) {
  const {outcome,git,script,exitCode,merges,reason}=record
  const success=outcome==='succeeded'
  return <section className="result">
    <h2 className={success?'success':'failure'}>
      {success?<CheckCircle2/>:<CircleAlert/>}
      {success?'Deployment complete':outcome==='failed'?'Deployment stopped':'Outcome unknown'}
    </h2>
    <div className="stage-summary">
      <span>Git <strong>{git}</strong></span>
      <span>Script <strong>{script==='violation'?'changed Git state':script}</strong>{exitCode!==null && ' · Exit '+exitCode}</span>
    </div>
    {reason && <p role="alert">{reason}</p>}
    {!success && !record.manual && <p className="hint">{git==='succeeded'
      ? 'Check the service and server logs before you review another run.'
      : 'Resolve the reported issue on the server, then refresh the branches for a new review.'}</p>}
    {record.manual && <p className="caution">Inspect the server folder and any completed steps before you try again.</p>}
    {record.checkout && <p>Checked out <strong>{record.checkout.branch}</strong> at <code>{record.checkout.commit}</code></p>}
    <ol>{record.sources.map((source,index)=>{
      const item=merges[index]
      return <li key={source.name}><strong>{source.name}</strong> · {item?.outcome==='skipped'?'Skipped, already included':item?.outcome??'Not run'}
        {item?.after && <code>{item.after}</code>}
        {item?.conflicts.map(path=><p key={path}>Conflict in <code>{path}</code></p>)}
      </li>
    })}</ol>
    {record.gitCommit && record.gitCommit!==record.finalCommit && <p>Merged commit <code>{record.gitCommit}</code></p>}
    {record.finalCommit && <p>Final position · {record.current??'Detached HEAD'} <code>{record.finalCommit}</code></p>}
    {record.backup && <p>Untracked files moved to <code>{record.backup}</code></p>}
  </section>
}

export function RunPanel({run,attempt,resolved,refresh,change}:{run:Run;attempt:string;resolved:(record:Receipt)=>void;refresh:()=>void;change:()=>void}) {
  const {review,record,error}=run
  const {root,base,target}=review.selection
  return <section className="panel run">
    <header>
      <h3>{root}</h3><p>origin/{base.name} → {target.name}</p>
      <p className="hint">Run ID · <code>{review.id}</code></p>
    </header>
    {!record && !error && <div role="status" className="loading"><LoaderCircle/>Deployment in progress…</div>}
    {error && <p role="alert">Outcome unknown. {error} Check this run ID before you start another deployment.</p>}
    {error && <StatusCheck id={review.id} attempt={attempt} resolved={resolved}/>}
    {record && <Result record={record}/>}
    <Progress events={run.events} sources={review.selection.sources}/>
    {record && <footer className="actions">
      <button onClick={change}>Change folder</button>
      <button className="primary" onClick={refresh}>Refresh branches</button>
    </footer>}
  </section>
}
