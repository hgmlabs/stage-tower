import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { LogOut, PanelBottomClose, PanelBottomOpen, SquareTerminal, UsersRound, X } from 'lucide-react'
import { Terminal, TerminalOpen } from './terminal'
import { Unresolved } from './recovery'
import { RepositoryView } from './branches'
import type { Connected } from './connection'
import { FolderPicker } from './folders'
import { Modal } from './servers'

type AccountProps = {
  session: Connected
  switchUser: (attempt: string, user: string | null) => Promise<void>
}

function SwitchUser({session, switchUser, close}: AccountProps & {close: () => void}) {
  const {attempt, server, runAs} = session
  const {username, host} = server.profile
  const [name, setName] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const valid = /^[A-Za-z_][A-Za-z0-9_.-]{0,63}$/.test(name)
  const current = runAs ?? username

  async function change(user: string | null) {
    if (busy || user === current || (user !== null && !valid)) return
    setBusy(true)
    setError('')
    try {
      await switchUser(attempt, user)
    } catch (reason) {
      setError(String(reason))
      setBusy(false)
    }
  }

  function cancel() {
    if (!busy) return close()
    void invoke('cancel_switch', {attempt}).catch(reason => setError(String(reason)))
  }

  return <Modal title="Switch server user" close={cancel}>
    <form className="switch-form" onSubmit={event => {event.preventDefault(); void change(name)}} autoComplete="off">
      <p>Connected as <strong>{username}@{host}</strong>. Folder access, Git and update scripts will use the selected account.</p>
      {runAs && <div className="spread">
        <span>Working as <strong>{runAs}</strong></span>
        <button type="button" disabled={busy} onClick={() => void change(null)}>Return to {username}</button>
      </div>}
      <label>Server username
        <input autoFocus required spellCheck={false} maxLength={64} autoCapitalize="none" aria-label="Server username"
          placeholder="deploy" value={name} disabled={busy} onChange={event => {setName(event.target.value); setError('')}}/>
      </label>
      {name && !valid && <p role="alert">Enter a username such as deploy or www-data.</p>}
      {name === current && <p className="hint">You are already using this account.</p>}
      <p className="hint">Switching opens the selected user's workspace and clears the current review. If sudo needs a password, your Mac will ask for it.</p>
      {error && <p role="alert">{error}</p>}
      <footer>
        <button type="button" onClick={cancel}>Cancel</button>
        <button className="primary" disabled={busy || !valid || current === name}>{busy ? 'Switching…' : 'Switch'}</button>
      </footer>
    </form>
  </Modal>
}

export function Workspace({session,disconnect,visible,switchUser}: AccountProps & {disconnect:()=>void;visible:boolean}) {
  const {server,attempt,home,runAs} = session
  const {name,username,host,port} = server.profile
  const [root,setRoot] = useState<string>()
  const [restoring,setRestoring] = useState(true)
  const [folderError,setFolderError] = useState('')
  useEffect(()=>{
    let active=true
    async function restore() {
      try {
        const path=await invoke<string|null>('last_folder',{attempt})
        if (!active || !path) return
        const repo=await invoke<{selected:string;root:string}>('resolve_folder',{attempt,path})
        if (!active) return
        if (repo.root!==path || repo.selected!==path) throw new Error('The repository root changed.')
        setRoot(path)
      } catch (reason) {
        if (active) setFolderError('Could not reopen the last folder. '+String(reason))
      } finally {
        if (active) setRestoring(false)
      }
    }
    void restore()
    return ()=>{active=false}
  },[attempt])

  function chooseFolder(path:string) {
    setFolderError('')
    setRoot(path)
    void invoke('remember_folder',{attempt,path}).catch(reason=>setFolderError('Could not remember this folder. '+String(reason)))
  }
  const [switching,setSwitching] = useState(false)
  const [running,setRunning] = useState(false)
  const [terminal,setTerminal] = useState<{id:string; hidden:boolean}>()
  const [closed,setClosed] = useState(0)
  return <>
    <header className="page-heading server-heading">
      <div className="grow"><h1>{name}</h1><p><span className="status online">Connected</span> · {username}@{host} · Port {port}</p>
        {runAs && <p className="account-indicator">Working as <strong>{runAs}</strong> · sudo</p>}
      </div>
      <div className="actions">
        {terminal ? <>
          <button className="terminal-toggle" aria-expanded={!terminal.hidden} aria-controls="server-terminal"
            onClick={()=>setTerminal({...terminal,hidden:!terminal.hidden})}>
            {terminal.hidden ? <><PanelBottomOpen/>Show terminal</> : <><PanelBottomClose/>Hide terminal</>}
          </button>
          <button onClick={()=>{setTerminal(undefined); setClosed(n=>n+1)}} title="End the remote shell">
            <X/>Close terminal
          </button>
        </> : <button onClick={()=>setTerminal({id:crypto.randomUUID(),hidden:false})} disabled={running}
          title={running?'Wait for the deployment to finish.':undefined}><SquareTerminal/>Open terminal</button>}
        <button onClick={()=>setSwitching(true)} disabled={running || !!terminal}
          title={terminal?'Close the terminal before switching users.':running?'Wait for the deployment to finish.':undefined}><UsersRound/>Switch user</button>
        <button onClick={disconnect}><LogOut/>Disconnect</button>
      </div>
    </header>
    {switching && <SwitchUser session={session} switchUser={switchUser} close={()=>setSwitching(false)}/>}
    <div className="workspace-body">
      <div className="workspace-scroll">
        <div className="workspace-content">
          <TerminalOpen.Provider value={!!terminal}>
            {visible && <Unresolved attempt={attempt}/>}
            {folderError && <p role="alert">{folderError}</p>}
            {restoring ? <p role="status">Opening workspace…</p> : root ? <RepositoryView key={root} root={root} session={session} change={()=>setRoot(undefined)}
                onRunning={setRunning} terminalRevision={closed}/>
              : <FolderPicker home={home} attempt={attempt} choose={chooseFolder}/>}
          </TerminalOpen.Provider>
        </div>
      </div>
      {terminal && <Terminal key={terminal.id} attempt={attempt} id={terminal.id} hidden={terminal.hidden || !visible}/>}
    </div>
  </>
}
