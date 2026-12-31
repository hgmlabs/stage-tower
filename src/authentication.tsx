import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { FolderOpen } from 'lucide-react'
import { ArrowUp, ArrowDown, Minus, Plus } from "lucide-react"
import type { Factor, Profile } from './servers'

type Change = (update: Partial<Profile>) => void
function FileField({label, path, onChange, optional}: {label: string; path?: string | null; onChange: (path: string) => void; optional?: boolean}) {
  const [error,setError] = useState('')
  async function pick() {
    try {
      const chosen = await invoke<string | null>('select_identity_file')
      if (chosen) onChange(chosen)
      setError('')
    } catch (reason) {setError(String(reason))}
  }
  return <div>
    <div className="file-input">
      <label>{label}<input spellCheck={false} autoCapitalize="none" placeholder="/Users/…" required={!optional} value={path ?? ''} onChange={e => onChange(e.target.value)}/></label>
      <button type="button" aria-label={'Browse for ' + label} onClick={() => void pick()}><FolderOpen/>Browse</button>
    </div>
    {error && <p role="alert">{error}</p>}
  </div>
}

export function AuthenticationFields({profile,change}: {profile: Profile; change: Change}) {
  const {authentication,certificateAgent} = profile
  const certificate = authentication === 'certificate'
  const file = authentication === 'privateKey' || (certificate && !certificateAgent)
  return <>
    {authentication === 'gssapi' && <p className="hint">Use a valid Kerberos ticket on this Mac. The app does not delegate credentials to the server.</p>}
    {authentication === 'hostBased' && <p className="hint">Requires a system host key, ssh-keysign and administrator-managed trust on the server.</p>}
    {authentication === 'multiple'  && <FactorOrder factors={profile.factors ?? []} change={factors => change({factors})}/>}
    {authentication === 'keyboardInteractive' && <p className="hint">Respond to each server challenge in the Mac dialog. Codes and approvals are never saved.</p>}
    {certificate && <>
      <FileField label="SSH user certificate" path={profile.certificateFile} onChange={value => change({certificateFile: value || null})}/>
      <label className="check"><input type="checkbox" checked={!!certificateAgent} onChange={e => change({certificateAgent:e.target.checked,identityFile:null})}/>Use the key and certificate loaded in the SSH agent</label>
    </>}
    {(file || authentication === 'automatic') &&
      <FileField label={file ? 'Private key' : 'Identity file (optional)'} optional={!file} path={profile.identityFile} onChange={value => change({identityFile:value || null})}/>}
    {authentication === 'agent' && <FileField label="Agent public key (optional)" optional path={profile.identityFile} onChange={value => change({identityFile: value || null})}/>}
    {authentication === 'securityKey' && <FileField label="FIDO2 key handle" path={profile.identityFile} onChange={value => change({identityFile: value || null})}/>}
    {(authentication === 'securityKey' || authentication === 'smartCard') && <>
      <FileField label={authentication === 'securityKey' ? 'Security key provider (optional)' : 'PKCS#11 provider'} optional={authentication === 'securityKey'} path={profile.providerFile} onChange={value => change({providerFile: value || null})}/>
      <p className="hint">Select a library from a trusted device vendor. Connect the device before signing in. The app never saves a PIN.</p>
    </>}
    {(authentication === 'agent' || certificate && certificateAgent) && <label>Agent socket (optional)<input placeholder="Use the system agent" value={profile.agentSocket ?? ''} onChange={e => change({agentSocket: e.target.value || null})}/></label>}
  </>
}

function FactorOrder({factors,change}: {factors:Factor[]; change:(list:Factor[])=>void}) {
  function replace(index:number,value:Factor) {
    change(factors.map((current,i)=> i===index ? value : current))
  }
  function move(index:number,by:number) {
    const values = factors.slice()
    values.splice(index+by,0,...values.splice(index,1))
    change(values)
  }
  return <section className="factor-order">
    <h3>Required factors</h3>
    <p className="hint">Match the server order. The app checks each step before opening a folder.</p>
    {factors.map((value,index)=><div key={index} className="factor">
      <div className="actions"><span>{index+1}.</span>
        <select aria-label={'Factor ' + (index+1)} value={value.type} onChange={event=>replace(index, event.target.value==='key' ?
          {type:'key',file:''} : {type:event.target.value as 'password'|'challenge'})}>
          <option value="key">Private key</option><option value="challenge">Keyboard-interactive</option><option value="password">Password</option>
        </select>
        <button type="button" className="icon" aria-label="Move factor up" disabled={index===0} onClick={()=>move(index,-1)}><ArrowUp/></button>
        <button type="button" className="icon" aria-label="Move factor down" disabled={index===factors.length-1} onClick={()=>move(index,1)}><ArrowDown/></button>
        <button type="button" className="icon" aria-label="Remove factor" disabled={factors.length<=2} onClick={()=>change(factors.filter((_,i)=>i!==index))}><Minus/></button>
      </div>
      {value.type==='key' && <FileField label={'Key for factor ' + (index+1)} path={value.file} onChange={file=>replace(index,{type:'key',file})}/>}
    </div>)}
    <button type="button" disabled={factors.length>=6} onClick={()=>change([...factors,{type:'key',file:''}])}><Plus/>Add factor</button>
  </section>
}
