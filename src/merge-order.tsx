import { useEffect, useRef, useState, type PointerEvent } from 'react'
import { flushSync } from 'react-dom'
import { GitMerge, GripVertical, X } from 'lucide-react'
import type { Branch } from './branches'
import type { Inspect } from './commits'

type Props={sources:Branch[];change:(sources:Branch[])=>void;inspect:Inspect}
type Gesture={pointer:number;name:string;start:number;scroll:number}
type Preview={from:number;to:number;shift:number}

function destination(list:HTMLOListElement,x:number,y:number) {
  const {top,bottom,left,right}=list.getBoundingClientRect()
  if(x<left || x>right || y<top || y>bottom)return -1
  const position=y-top+list.scrollTop
  return Array.from(list.children).findIndex(row=>row instanceof HTMLElement && position<row.offsetTop+row.offsetHeight)
}

export function SourceOrder({sources,change,inspect}:Props) {
  const gesture=useRef<Gesture | undefined>(undefined)
  const dragged=useRef(false)
  const [preview,setPreview]=useState<Preview>()
  const sortable=sources.length>1

  function cancel() {
    gesture.current=undefined
    setPreview(undefined)
  }
  useEffect(()=>{
    const escape=(event:KeyboardEvent)=>{if(event.key==='Escape')cancel()}
    window.addEventListener('keydown',escape)
    window.addEventListener('blur',cancel)
    return ()=>{
      window.removeEventListener('keydown',escape)
      window.removeEventListener('blur',cancel)
    }
  },[])

  function move(from:number,to:number) {
    if(from<0 || from===to || to<0 || to>=sources.length)return
    const next=sources.slice()
    next.splice(to,0,...next.splice(from,1))
    change(next)
  }
  function begin(event:PointerEvent<HTMLLIElement>,name:string) {
    if(!event.isPrimary || event.button!==0)return
    dragged.current=false
    const target=event.target as Element
    if(!sortable || target.closest('.icon'))return
    const row=event.currentTarget
    const capture=target.closest('.branch-link')??row
    capture.setPointerCapture(event.pointerId)
    gesture.current={pointer:event.pointerId,name,start:event.clientY,scroll:row.parentElement!.scrollTop}
  }
  function track(event:PointerEvent<HTMLOListElement>) {
    const active=gesture.current
    if(!active || active.pointer!==event.pointerId)return
    const shift=event.clientY-active.start
    if(!dragged.current && Math.abs(shift)<4)return
    dragged.current=true
    const list=event.currentTarget
    const {top,bottom}=list.getBoundingClientRect()
    if(event.clientY<top+16)list.scrollTop-=8
    if(event.clientY>bottom-16)list.scrollTop+=8
    setPreview({from:sources.findIndex(item=>item.name===active.name),
      to:destination(list,event.clientX,event.clientY),shift:shift+list.scrollTop-active.scroll})
  }
  function finish(event:PointerEvent<HTMLOListElement>) {
    const active=gesture.current
    if(!active || active.pointer!==event.pointerId)return
    // A short native drag may deliver the final position only on release.
    const moved=dragged.current || Math.abs(event.clientY-active.start)>=4
    cancel()
    if(!moved)return
    dragged.current=true
    move(sources.findIndex(item=>item.name===active.name),destination(event.currentTarget,event.clientX,event.clientY))
  }
  function marker(index:number) {
    if(!preview)return
    if(index===preview.from)return 'moving'
    if(index===preview.to)return preview.from>index?'drop-before':'drop-after'
  }

  return <section>
    <h3><GitMerge/>Merge order ({sources.length})</h3>
    <ol className="order" aria-label="Merge order" aria-live="polite" onPointerMove={track}
      onPointerUp={finish} onPointerCancel={cancel} onLostPointerCapture={cancel}
      onClickCapture={event=>{if(dragged.current && event.detail>0)event.stopPropagation()}}>
      {sources.map(({name,remote},index)=><li key={name} data-sortable={sortable} className={marker(index)}
        onPointerDown={event=>begin(event,name)}
        style={preview?.from===index?{transform:'translateY('+preview.shift+'px)'}:undefined}>
        <span className="drag-grip" role="slider" tabIndex={sortable?0:-1} aria-disabled={!sortable}
          aria-label={'Merge position for '+name} aria-orientation="vertical" aria-valuemin={1}
          aria-valuenow={index+1} aria-valuemax={sources.length} aria-valuetext={(index+1)+' of '+sources.length}
          title={sortable?'Drag to reorder':'Add another branch to reorder'}
          onKeyDown={event=>{
            if(!sortable || gesture.current)return
            const positions:Record<string,number>={ArrowUp:index-1,ArrowDown:index+1,Home:0,End:sources.length-1}
            if(!Object.hasOwn(positions,event.key))return
            event.preventDefault()
            flushSync(()=>move(index,positions[event.key]))
            event.currentTarget.focus()
          }}><GripVertical/></span>
        <span className="order-number">{index+1}</span>
        <button className="branch-link grow" aria-label={'Inspect origin/'+name} onClick={()=>inspect(sources[index],'remote')}>
          <strong>{name}</strong><code>{remote?.slice(0,10)}</code>
        </button>
        <button className="icon" aria-label={'Remove '+name} onClick={()=>change(sources.filter(item=>item.name!==name))}><X/></button>
      </li>)}
    </ol>
    {!sources.length && <p className="placeholder">Add at least one remote branch. Merges run from top to bottom.</p>}
  </section>
}
