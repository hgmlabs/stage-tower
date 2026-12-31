import { useContext, useEffect, useRef, useState } from 'react'
import { TerminalOpen } from './terminal'
import { invoke } from '@tauri-apps/api/core'
import { FileSearch } from 'lucide-react'
import { Modal } from './servers'
import type { Connected } from './connection'
import type { Branch } from './branches'

export type Pin={name:string;commit:string}
export type Request={root:string;origin:string;base:Pin;target:Branch;sources:Pin[];script:string}
type Snapshot={
  current:string|null;head:string;script:string;scriptId:string;lost:string[]
  staged:string[];unstaged:string[];untracked:string[];ignored:number
}
export type Review={id:string;selection:Request;snapshot:Snapshot}

function Paths({action,items}:{action:string;items:string[]}) {
  if (!items.length) return null
  return <div className="review-paths"><strong>{action} ({items.length})</strong>
    <ul>{items.map(item=><li key={item}><code>{item}</code></li>)}</ul>
  </div>
}

function Contents({review,session}:{review:Review;session:Connected}) {
  const {selection,snapshot}=review
  const {base,target,sources}=selection
  const {host,username,port}=session.server.profile
  return <div className="review">
    <dl>
      <dt>Server</dt><dd>{username}@{host} · Port {port}</dd>
      <dt>Run as</dt><dd><strong>{session.runAs ?? username}</strong>{session.runAs ? ' · sudo' : ' · SSH user'}</dd>
      <dt>Folder</dt><dd><code>{selection.root}</code></dd>
      <dt>Origin</dt><dd><code>{selection.origin}</code></dd>
      <dt>Current</dt><dd>{snapshot.current??'Detached HEAD'} <code>{snapshot.head}</code></dd>
    </dl>
    <h3>{target.local?'Reset':'Create'} {target.name} at origin/{base.name}</h3>
    <dl>
      <dt>Old target</dt><dd><code>{target.local??'No local branch yet'}</code></dd>
      <dt>New base</dt><dd><code>{base.commit}</code></dd>
      {target.remote && <><dt>Remote target</dt><dd><code>{target.remote}</code> · unchanged</dd></>}
    </dl>
    <Paths action="Local commits removed from the target at reset" items={snapshot.lost}/>
    <h3>Local files</h3>
    <Paths action="Discard staged edits" items={snapshot.staged}/>
    <Paths action="Discard unstaged edits" items={snapshot.unstaged}/>
    <Paths action="Move untracked files to a private run folder" items={snapshot.untracked}/>
    {!snapshot.staged.length&&!snapshot.unstaged.length&&!snapshot.untracked.length&&<p>No edits or untracked files to clear.</p>}
    <p>Keep ignored files in place ({snapshot.ignored}). A path collision stops the reset.</p>
    <h3>Merge in this order</h3>
    <ol>{sources.map(item=><li key={item.name}><strong>origin/{item.name}</strong> <code>{item.commit}</code></li>)}</ol>
    <h3>Run once after all merges succeed</h3>
    <code>{snapshot.script}</code>
    {snapshot.script!==selection.script && <p>Selected via <code>{selection.script}</code></p>}
    <p className="caution">This resets the target and discards reviewed edits. The folder can show intermediate files. A script error leaves the merged commits in place.</p>
  </div>
}

export function ReviewButton({session,selection,start}:{session:Connected;selection:Request|null;start:(review:Review)=>void}) {
  const {attempt}=session
  const terminalOpen=useContext(TerminalOpen)
  const [pending,setPending]=useState(false)
  const [review,setReview]=useState<Review>()
  const [error,setError]=useState('')
  const active=useRef(true)
  const ticket=useRef<string|undefined>(undefined)
  function discard() {
    const id=ticket.current
    ticket.current=undefined
    if (id) void invoke('cancel_review',{attempt,id}).catch(reason=>{if(active.current)setError(String(reason))})
  }
  useEffect(()=>{
    active.current=true
    return ()=>{active.current=false;discard()}
  },[attempt])
  async function inspect() {
    if (terminalOpen || pending || !selection) return
    setPending(true)
    setError('')
    try {
      const result=await invoke<Review>('review',{attempt,selection})
      ticket.current=result.id
      if (!active.current) return discard()
      setReview(result)
    } catch(reason) {if(active.current)setError(String(reason))}
    finally {if(active.current)setPending(false)}
  }
  function cancel() { discard(); setReview(undefined) }
  function confirm() {
    if(!review || ticket.current!==review.id)return
    ticket.current=undefined
    setReview(undefined)
    start(review)
  }
  return <>
    <button className="primary" disabled={terminalOpen || !selection || pending} onClick={inspect}><FileSearch/>{pending?'Checking server…':'Review changes'}</button>
    {terminalOpen && <p className="hint">Close the terminal to review changes.</p>}
    {error && <p role="alert">{error}</p>}
    {review && <Modal title="Review deployment" close={cancel}>
      <Contents review={review} session={session}/>
      <footer><button onClick={cancel}>Cancel</button><button className="danger" onClick={confirm}>Reset and deploy</button></footer>
    </Modal>}
  </>
}
