import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import { AppUpdates } from './app-updates'
import { History } from './history'
import { FolderGit2, LockKeyhole, Server, History as HistoryIcon } from 'lucide-react'
import { Servers } from './servers'
import { useConnection } from './connection'
import { Workspace } from './workspace'
import mark from '../src-tauri/icons/128x128.png'
import './styles.css'
import './workspace.css'

function App() {
  const [history,setHistory]=useState(false)
  const session = useConnection()
  const current = session.connection
  const connected = current?.state === 'connected' && !!current.home
  return <div className="shell">
    <aside>
      <header className="brand"><img src={mark} width="38" height="38" alt=""/>Stage Tower</header>
      <nav aria-label="Workspace">
        <button aria-current={!history&&!connected ? 'page' : undefined} onClick={() => {setHistory(false);if (connected) session.disconnect()}}><Server/>Servers</button>
        {connected && <button aria-current={!history?'page':undefined} onClick={()=>setHistory(false)}><FolderGit2/>Deployment</button>}
        <button aria-current={history?'page':undefined} onClick={()=>setHistory(true)}><HistoryIcon/>History</button>
      </nav>
      <AppUpdates disabled={!!connected || current?.state==='testing' || current?.state==='connecting'}/>
      <footer><LockKeyhole/>{connected ? 'SSH connected' : 'Secure Shell'}</footer>
    </aside>
    <main hidden={history}>{connected
      ? <Workspace key={current.attempt} visible={!history} session={{...current,home:current.home!}} disconnect={session.disconnect} switchUser={session.switchUser}/>
      : <Servers session={session}/>}</main>
    {history && <main><History session={connected?{...current,home:current.home!}:undefined}/></main>}
  </div>
}
createRoot(document.getElementById('root')!).render(<App />)
