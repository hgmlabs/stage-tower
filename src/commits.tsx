import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { ChevronLeft, ChevronRight, GitCommitHorizontal, LoaderCircle, X } from 'lucide-react'
import type { Branch } from './branches'
import { Modal } from './servers'
import { FileDiff } from './file-diff'
import './commits.css'

type Side = 'remote' | 'local'
export type Inspect = (branch:Branch, side?:Side) => void
export type Focus = {branch:Branch; side:Side}
type Source = {attempt:string; reference:{root:string; name:string; tip:string; side:Side}}
type Commit = {id:string; subject:string; author:string; date:string; files:number; additions:number; deletions:number}
type Page = {kind:'commits'; items:Commit[]; more:boolean}
type Change = {status:'A'|'D'|'R'|'T'|'M'; path:string; previous:string|null}
type Files = {kind:'files'; items:Change[]; parents:string[]}
type Patch = {kind:'patch'; text:string; binary:boolean}
type View = {kind:'commits';offset:number} | {kind:'files';commit:string} | {kind:'patch';commit:string;file:number}
const statuses = {A:'Added',D:'Deleted',R:'Renamed',M:'Modified',T:'Type changed'}

// Keep only the visible result. Late responses cannot update another branch, page or file.
function useInspection<T extends Page | Files | Patch>(source:Source, view:View) {
  const key=JSON.stringify([source,view])
  const [result,setResult]=useState<{key:string;data?:T;error?:string}>()
  useEffect(()=>{
    let current=true
    invoke<T>('inspect_branch',{...source,view}).then(data=>{
      if(data.kind!==view.kind) throw new Error('Unexpected Git response.')
      if(current)setResult({key,data})
    }).catch(reason=>{if(current)setResult({key,error:String(reason)})})
    return ()=>{current=false}
  },[key])
  return result?.key===key ? result : undefined
}

function Pending({error,message}:{error?:string;message:string}) {
  if(error)return <p role="alert">{error}</p>
  return <p className="loading" role="status"><LoaderCircle/>{message}</p>
}

function PatchView({source,commit,file,change}:{source:Source;commit:string;file:number;change:Change}) {
  const result=useInspection<Patch>(source,{kind:'patch',commit,file})
  return <section className="patch" aria-label="File diff">
    <div className="patch-path"><code>{change.previous && <>{change.previous} → </>}{change.path}</code></div>
    {!result?.data ? <Pending error={result?.error} message="Loading file diff…"/>
      : result.data.binary ? <p className="diff-note">Binary file. No text diff is available.</p>
      : <FileDiff text={result.data.text}/>}
  </section>
}

const fileCount=(count:number)=>count+(count===1?' file':' files')
const lineCount=(count:number)=>count+(count===1?' line':' lines')
const summary=({files,additions,deletions}:Commit)=>
  fileCount(files)+' changed, '+lineCount(additions)+' added, '+lineCount(deletions)+' removed'

function CommitStats({commit}:{commit:Commit}) {
  return <span className="commit-stats" title={summary(commit)}>
    <span>{fileCount(commit.files)}</span>
    <span className="added-lines">+{commit.additions}</span>
    <span className="removed-lines">−{commit.deletions}</span>
  </span>
}

function CommitFiles({source,commit}:{source:Source;commit:Commit}) {
  const result=useInspection<Files>(source,{kind:'files',commit:commit.id})
  const [index,setIndex]=useState(0)
  if(!result?.data)return <Pending error={result?.error} message="Loading changed files…"/>
  const {items,parents}=result.data
  if(!items.length)return <p className="diff-note">This commit has no file changes.</p>
  return <>
    <p className="compare-note"><CommitStats commit={commit}/> · {parents.length
      ? <>Compared with {parents.length>1?'first parent':'parent'} <code title={parents[0]}>{parents[0].slice(0,10)}</code></>
      : 'Initial commit'}</p>
    <div className="file-browser">
      <section aria-label="Changed files" className="changed-files">
        {items.map(({status,path,previous},position)=><button key={position} aria-pressed={index===position}
          onClick={()=>setIndex(position)} aria-label={statuses[status]+' '+path}>
          <span className={'change-'+status} title={statuses[status]}>{status}</span>
          <span className="grow">{previous && <small>{previous} →</small>}{path}</span>
        </button>)}
      </section>
      <PatchView key={index} source={source} commit={commit.id} file={index} change={items[index]}/>
    </div>
  </>
}

const label=(selection:Source['reference'])=>(selection.side==='local'?'Server local · ':'origin/')+selection.name
const formatted=(date:string)=>new Date(date).toLocaleDateString(undefined,{day:'numeric',month:'short',year:'numeric'})

function CommitList({source}:{source:Source}) {
  const [offset,setOffset]=useState(0)
  const [commit,setCommit]=useState<Commit>()
  const result=useInspection<Page>(source,{kind:'commits',offset})
  const page=result?.data
  const size=40
  return <>
    {page && <div className="commit-list" key={offset}>
      {page.items.map(item=><button key={item.id} onClick={()=>setCommit(item)} aria-label={'Show changes for '+item.id}
        aria-description={item.subject+' · '+item.author+' · '+formatted(item.date)+' · '+summary(item)}>
        <code title={item.id}>{item.id.slice(0,10)}</code>
        <span className="commit-info">
          <strong title={item.subject}>{item.subject || '(No subject)'}</strong>
          <span title={item.author}>{item.author}</span>
          <time dateTime={item.date} title={item.date}>{formatted(item.date)}</time>
        </span>
        <CommitStats commit={item}/><ChevronRight/>
      </button>)}
      {!page.items.length && <p className="hint">No commits on this page.</p>}
    </div>}
    {!page && <Pending error={result?.error} message="Loading commits…"/>}
    {!!(offset || page?.more) && <div className="commit-pages">
      {page && <span className="hint">{offset+1}–{offset+page.items.length}</span>}
      <button disabled={!offset} onClick={()=>setOffset(offset-size)}><ChevronLeft/>Newer</button>
      <button disabled={!page?.more} onClick={()=>setOffset(offset+size)}>Older<ChevronRight/></button>
    </div>}
    {commit && <Modal title="Commit changes" close={()=>setCommit(undefined)}>
      <div className="commit-details">
        <h3>{commit.subject || '(No subject)'}</h3>
        <p>{label(source.reference)} · {commit.author} · <time dateTime={commit.date}>{new Date(commit.date).toLocaleString()}</time></p>
        <code>{commit.id}</code>
      </div>
      <CommitFiles source={source} commit={commit}/>
    </Modal>}
  </>
}

type BrowserProps={attempt:string;root:string;focus:Focus;inspect:Inspect;close:()=>void}
export function Commits({attempt,root,focus,inspect,close}:BrowserProps) {
  const {branch,side}=focus
  const reference={root,name:branch.name,side,tip:branch[side]!}
  const panel=useRef<HTMLElement>(null)
  useEffect(()=>{panel.current?.scrollIntoView?.({block:'nearest'})},[focus])
  return <section ref={panel} className="commits" aria-label="Branch commits">
    <div className="spread">
      <h3 className="grow"><GitCommitHorizontal/>Commits <span>{label(reference)}</span></h3>
      {branch.local && branch.remote && <div className="ref-switch">
        <button aria-pressed={side==='local'} onClick={()=>inspect(branch,'local')}>Server local</button>
        <button aria-pressed={side==='remote'} onClick={()=>inspect(branch,'remote')}>Origin</button>
      </div>}
      <button className="icon" aria-label="Close commits" onClick={close}><X/></button>
    </div>
    <CommitList key={side+':'+branch.name} source={{attempt,reference}}/>
  </section>
}
