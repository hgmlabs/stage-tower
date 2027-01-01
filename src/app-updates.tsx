import { useCallback, useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { ArrowDownToLine, CheckCircle2, LoaderCircle } from 'lucide-react'
import { invoke } from '@tauri-apps/api/core'
import { version } from '../package.json'
import { Modal } from './server-form'

type Offer = {version:string; size:number; manifestHash:string}
type Status = {step:'checking'|'current'|'installing'} | {step:'ready';offer:Offer} | {step:'error';message:string}
const checkInterval = 30 * 60 * 1000

export function AppUpdates({disabled}:{disabled:boolean}) {
  const [status,setStatus]=useState<Status>()
  const [available,setAvailable]=useState(false)
  const pending=useRef<Promise<Offer|null> | null>(null)
  const busy=status?.step==='checking' || status?.step==='installing'

  const check=useCallback(async (mode:'background'|'manual')=>{
    if(mode==='manual')setStatus({step:'checking'})
    try {
      // A manual check can join a request already running in the background.
      pending.current ??= invoke<Offer|null>('check_app_update')
      const offer=await pending.current
      setAvailable(!!offer)
      if(mode==='manual')setStatus(offer ? {step:'ready',offer} : {step:'current'})
    } catch(reason) {
      // Keep the last confirmed result when a scheduled check cannot reach GitHub.
      if(mode==='manual')setStatus({step:'error',message:String(reason)})
    } finally {
      pending.current=null
    }
  },[])

  useEffect(()=>{
    const poll=()=>void check('background')
    poll()
    const timer=window.setInterval(poll,checkInterval)
    return ()=>window.clearInterval(timer)
  },[check])

  function checkNow() {
    if(!disabled && !busy)void check('manual')
  }
  async function install(offer:Offer) {
    if(disabled || status?.step!=='ready')return
    setStatus({step:'installing'})
    try {
      await invoke('install_app_update',{offer})
    } catch(reason) {setStatus({step:'error',message:String(reason)})}
  }

  return <>
    <button className={available?'app-updates':'app-updates version-only'} disabled={disabled} aria-label="Check for updates"
      title={disabled?'Disconnect before updating Stage Tower.':'Check for updates'} onClick={checkNow}>
      {available && <><ArrowDownToLine/>Updates</>}
      <span>v{version}</span>
    </button>
    {status && createPortal(<Modal title="Stage Tower updates" locked={busy} close={()=>setStatus(undefined)}>
      <p>Installed version <strong>{version}</strong> · Apple Silicon</p>
      {status.step==='checking' && <p role="status" className="loading"><LoaderCircle/>Checking GitHub releases…</p>}
      {status.step==='current' && <p role="status" className="update-current"><CheckCircle2/>No newer release is available.</p>}
      {status.step==='ready' && <p>Version <strong>{status.offer.version}</strong> is available
        ({(status.offer.size/1048576).toFixed(1)} MB). Stage Tower will verify the signed update, install it and restart.</p>}
      {status.step==='installing' && <p role="status" className="loading"><LoaderCircle/>Downloading and verifying the update…</p>}
      {status.step==='error' && <p role="alert">{status.message}</p>}
      {!busy && <footer>
        <button onClick={()=>setStatus(undefined)}>{status.step==='ready'?'Later':'Done'}</button>
        {status.step==='ready' && <button className="primary" onClick={()=>install(status.offer)}>Install and restart</button>}
        {status.step==='error' && <button className="primary" onClick={checkNow}>Try again</button>}
      </footer>}
    </Modal>,document.body)}
  </>
}
