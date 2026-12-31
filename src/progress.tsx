import { useEffect, useRef } from 'react'
import type { Pin } from './review'

export type Event = {id:string;sequence:number;kind:'step'|'output';text:string;position?:number|null}
const steps:Record<string,string>={
  preflight:'Checking the lock and reviewed inputs', validated:'Review verified',
  protect:'Checking for file collisions', isolate:'Moving untracked files to the private run folder',
  cleanup:'Clearing reviewed edits', clean:'Working files ready',
  checkout:'Checking out the local target', verifiedCheckout:'Verified branch and base commit',
  merge:'Checking source', merging:'Merging', merged:'Merged', included:'Skipped an already included source',
  gitComplete:'All Git checks passed', scriptStarting:'Starting the update script',
  scriptRunning:'Update script running', scriptExited:'Checking the script result', complete:'All steps complete'
}

export function Progress({events,sources}:{events:Event[];sources:Pin[]}) {
  const log=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    if(log.current)log.current.scrollTop=log.current.scrollHeight
  },[events])
  if(!events.length)return null
  return <div role="log" aria-label="Read-only run progress" className="progress" ref={log}>
    {events.map(item=><div key={item.sequence}>
      <span>{item.sequence}</span>
      {item.kind==='step'?steps[item.text]:<code>{item.text}</code>}
      {item.position && <strong> · {sources[item.position-1]?.name}</strong>}
    </div>)}
  </div>
}
