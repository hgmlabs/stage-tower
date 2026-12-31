import { useState } from 'react'
import { createPortal } from 'react-dom'
import { ArrowDownToLine, CheckCircle2, LoaderCircle } from 'lucide-react'
import { invoke } from '@tauri-apps/api/core'
import { version } from '../package.json'
import { Modal } from './server-form'

type Offer = {version:string; packageId:number; size:number; manifestId:number; manifestSize:number}
type Status = {step:'checking'|'current'|'installing'} | {step:'ready';offer:Offer} | {step:'error';message:string}

export function AppUpdates({disabled}:{disabled:boolean}) {
  const [status,setStatus]=useState<Status>()
  const busy=status?.step==='checking' || status?.step==='installing'
  async function check() {
    if(disabled || busy)return
    setStatus({step:'checking'})
    try {
      const offer=await invoke<Offer|null>('check_app_update')
      setStatus(offer ? {step:'ready',offer} : {step:'current'})
    } catch(reason) {setStatus({step:'error',message:String(reason)})}
  }
  async function install(offer:Offer) {
    if(disabled || status?.step!=='ready')return
    setStatus({step:'installing'})
    try {
      await invoke('install_app_update',{offer})
    } catch(reason) {setStatus({step:'error',message:String(reason)})}
  }

  return <>
    <button className="app-updates" disabled={disabled} aria-label="Check for updates"
      title={disabled?'Disconnect before updating Stage Tower.':'Check for updates'} onClick={check}>
      <ArrowDownToLine/>Updates <span>v{version}</span>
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
        {status.step==='error' && <button className="primary" onClick={check}>Try again</button>}
      </footer>}
    </Modal>,document.body)}
  </>
}
