import { RouteFields } from './routes'
import { AuthenticationFields } from './authentication'
import { useConnectionTest } from './connection'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Activity, CheckCircle2, X } from 'lucide-react'

const advancedMethods = {
  automatic: 'Automatic',
  agent: 'SSH agent', certificate: 'SSH certificate', keyboardInteractive: 'Keyboard-interactive',
  multiple: 'Multiple factors', securityKey: 'FIDO2 security key', smartCard: 'PKCS#11 smart card',
  gssapi: 'Kerberos (GSSAPI)', hostBased: 'Host-based',
}
export const methods = {password: 'Password', privateKey: 'Private key', ...advancedMethods}
export type Authentication = keyof typeof methods
export type Factor = {type: 'key'; file: string} | {type: 'password' | 'challenge'}
export type Profile = { name: string; host: string; username: string; port: number; authentication: Authentication; timeout: number; identityFile?: string | null; certificateFile?: string | null; certificateAgent?: boolean; agentSocket?: string | null; providerFile?: string | null; factors?: Factor[]; alias?:string | null; jumpHosts?:string[] }
export type Server = { id: string; profile: Profile; projectId: string; tags: string[] }
export type Project = { id: string; name: string }
export type Catalog = {projects: Project[]; servers: Server[]}
export type Destination = {projectId: string; server?: Server}
const initial: Profile = { name: '', host: '', username: '', port: 22, authentication: 'password', timeout: 60 }

function AuthenticationMethod({value,change}: {value:Authentication; change:(values:Partial<Profile>)=>void}) {
  const advanced = value in advancedMethods
  function choose(authentication: Authentication) {
    change({
      authentication, identityFile:null, certificateFile:null, certificateAgent:false,
      agentSocket:null, providerFile:null,
      factors: authentication === 'multiple' ? [{type:'key',file:''},{type:'challenge'}] : [],
    })
  }
  return <div className="authentication-method">
    <label>Authentication<select aria-label="Authentication" value={advanced ? 'advanced' : value}
      onChange={event=>choose(event.target.value === 'advanced' ? 'automatic' : event.target.value as Authentication)}>
      <option value="password">{methods.password}</option>
      <option value="privateKey">{methods.privateKey}</option>
      <option value="advanced">Advanced</option>
    </select></label>
    {advanced && <label>Advanced method<select aria-label="Advanced method" value={value}
      onChange={event=>choose(event.target.value as Authentication)}>
      {Object.entries(advancedMethods).map(([id,label])=><option key={id} value={id}>{label}</option>)}
    </select></label>}
  </div>
}

export function Modal({title, close, children, locked=false}: {title: string; close: () => void; children: ReactNode; locked?: boolean}) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const element = dialog.current!
    element.showModal()
    element.querySelector('input')?.focus()
    return () => element.close()
  }, [])
  return <dialog aria-label={title} ref={dialog} onCancel={event => {event.preventDefault(); if (!locked) close()}}>
    <header className="spread"><h2>{title}</h2><button className="icon" disabled={locked} onClick={close} aria-label="Close"><X/></button></header>
    {children}
  </dialog>
}

export function ProjectForm({project,saved,close}: {project?:Project;saved:(project:Project)=>void;close:()=>void}) {
  const [name,setName] = useState(project?.name ?? '')
  const [error,setError] = useState('')
  const [busy,setBusy] = useState(false)
  async function save() {
    if (busy || !name.trim()) return
    setBusy(true)
    try {
      saved(await invoke<Project>(project ? 'rename_project' : 'add_project',{id:project?.id,name:name.trim()}))
    } catch(reason) {
      setError(String(reason))
      setBusy(false)
    }
  }
  return <Modal title={project ? "Rename project" : "Add project"} close={close}>
    <form autoComplete="off" onSubmit={event=>{event.preventDefault();void save()}}>
      <label>Project name<input autoFocus required maxLength={80} placeholder="Storefront"
        value={name} onChange={event=>{setName(event.target.value);setError('')}}/></label>
      {error && <p role="alert">{error}</p>}
      <footer><button type="button" onClick={close}>Cancel</button>
        <button className="primary" disabled={busy || !name.trim()}>{project ? 'Save project' : 'Create project'}</button></footer>
    </form>
  </Modal>
}

function tagValues(value: string) {
  const entries = value.split(',').map(name=>name.trim()).filter(Boolean)
  const unique = new Map<string,string>()
  for (const name of entries) {
    if (!unique.has(name.toLowerCase())) unique.set(name.toLowerCase(),name)
  }
  return [...unique.values()]
}

export function ServerForm({server, projectId, projects, choices, close, saved}: Destination & {projects:Project[]; choices:Server[]; close: () => void; saved: (server: Server) => void}) {
  const [profile, setProfile] = useState(server?.profile ?? initial)
  const [destination,setDestination] = useState(projectId)
  const [labels,setLabels] = useState(server?.tags.join(', ') ?? '')
  const tags = tagValues(labels)
  const [error, setError] = useState('')
  const [saving, setSaving] = useState(false)
  const [forgot, setForgot] = useState(false)
  const {result,test,reset} = useConnectionTest()
  const testing = result?.state === 'testing'
  const data = {...profile, name: profile.name.trim()}
  function change(values: Partial<Profile>) {
    reset()
    setError('')
    setProfile(current => ({...current, ...values}))
  }
  async function save() {
    if (saving || testing) return
    if (tags.length > 20 || tags.some(tag=>Array.from(tag).length>32)) {
      setError('Use up to 20 tags with 32 characters each.')
      return
    }
    setSaving(true)
    setError('')
    try {
      saved(await invoke<Server>(server ? 'edit_server' : 'add_server', {id: server?.id, projectId: destination, tags, profile: data}))
    } catch (reason) {
      setError(String(reason))
      setSaving(false)
    }
  }
  return <Modal title={server ? 'Edit server' : 'Add server'} close={close} locked={saving}>
    <form className="server-form" onSubmit={event => {event.preventDefault(); void save()}} autoComplete="off">
      <fieldset disabled={testing || saving}>
        <label>Project<select required aria-label="Project" value={destination} onChange={event=>setDestination(event.target.value)}>
          {projects.map(item=><option key={item.id} value={item.id}>{item.name}</option>)}
        </select></label>
        <label>Server name<input required aria-label="Server name" autoFocus maxLength={128} placeholder="Staging" value={profile.name} onChange={e => change({name: e.target.value})}/></label>
        <div className="server-tags">
          <label>Tags <input aria-label="Tags" value={labels} placeholder="production, api, europe"
            spellCheck={false} onChange={event=>setLabels(event.target.value)}/></label>
          <p className="hint">Separate tags with commas.</p>
          {!!tags.length && <div className="tag-list">{tags.map(name=>
            <button key={name} type="button" className="server-tag" aria-label={'Remove tag '+name}
              onClick={()=>setLabels(tags.filter(tag=>tag!==name).join(', '))}>{name}<X/></button>)}</div>}
        </div>
        <div className="host-fields">
          <label>Host<input required aria-label="Host" spellCheck={false} maxLength={254} placeholder="staging.example.com" value={profile.host} onChange={e => change({host: e.target.value})}/></label>
          <label>Port<input required type="number" min={1} max={65535} value={profile.port || ''} onChange={e => change({port: Number(e.target.value)})}/></label>
        </div>
        <label>Username<input required aria-label="Username" spellCheck={false} maxLength={128} placeholder="deploy" value={profile.username} onChange={e => change({username: e.target.value})}/></label>
        <AuthenticationMethod value={profile.authentication} change={change}/>
        <AuthenticationFields profile={profile} change={change}/>
        <label>Connection timeout (seconds)<input required type="number" min={5} max={300} value={profile.timeout || ''} onChange={e => change({timeout: Number(e.target.value)})}/></label>
        {server && ['password','privateKey','certificate'].includes(server.profile.authentication) &&
          <button type="button" disabled={forgot} onClick={() => void invoke('forget_credential',{id: server.id})
            .then(() => {reset(); setForgot(true)}).catch(reason => setError(String(reason)))}>
            {forgot ? 'Saved credential removed' : 'Forget saved credential'}</button>}
        <RouteFields choices={choices} profile={profile} change={change}/>
      </fieldset>
      <footer>
        {!result && !error && <p className="hint">Saving keeps this server disconnected.</p>}
        {testing && <p role="status">Testing connection…</p>}
        {result?.state==='passed' && <p role="status" className="test-passed"><CheckCircle2/>Connection test passed</p>}
        {result?.state==='failed' && <p role="alert">{result.message}</p>}
        {error && <p role="alert">{error}</p>}
        {testing ? <button type="button" onClick={reset}>Cancel test</button> :
          <button type="button" disabled={saving} onClick={event=>{
            if (!event.currentTarget.form?.reportValidity()) return
            setError('')
            void test(server?.id,destination,data)
          }}><Activity/>Test connection</button>}
        <button type="button" disabled={saving} onClick={close}>Cancel</button>
        <button className="primary" disabled={saving || testing}>Save server</button>
      </footer>
    </form>
  </Modal>
}
