import { useConnection } from './connection'
import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Activity, FolderPlus, Plug, Plus, Server as ServerIcon, Pencil, Trash2 } from 'lucide-react'
import { ServerDirectory } from './server-directory'
import { methods, Modal, ServerForm, ProjectForm, type Catalog, type Destination, type Project, type Server } from './server-form'
export { methods, Modal, type Authentication, type Factor, type Profile, type Project, type Server } from './server-form'

export function Servers({session}: {session:ReturnType<typeof useConnection>}) {
  const { connection, connect, disconnect } = session
  const [servers, setServers] = useState<Server[]>()
  const [projects,setProjects] = useState<Project[]>([])
  const [revision,refreshDirectory] = useState(0)
  const [projectForm,setProjectForm] = useState<Project | 'create'>()
  const [deleting,setDeleting] = useState<Project>()
  const [editing, setEditing] = useState<Destination>()
  const [removing, setRemoving] = useState<Server>()
  const [removeError, setRemoveError] = useState('')
  async function remove(server: Server) {
    try {
      await invoke('remove_server', {id: server.id})
      setServers(items => items?.filter(item => item.id !== server.id))
      refreshDirectory(n=>n+1)
      setRemoving(undefined)
    } catch (reason) {setRemoveError(String(reason))}
  }
  async function removeProject(project:Project) {
    try {
      await invoke('remove_project',{id:project.id})
      setProjects(items=>items.filter(item=>item.id!==project.id))
      refreshDirectory(n=>n+1)
      setDeleting(undefined)
    } catch (reason) {setRemoveError(String(reason))}
  }
  const [error, setError] = useState('')
  useEffect(() => {
    invoke<Catalog>('list_servers').then(catalog=>{
      setProjects(catalog.projects)
      setServers(catalog.servers)
    }).catch(reason => setError(String(reason)))
  }, [])
  const addButton = <button className="primary" onClick={() => setProjectForm('create')}><Plus/>Add project</button>
  return <>
    <header className="page-heading">
      <div><h1>Servers</h1><p>Manage SSH connections by project.</p></div>
      {!!projects.length && addButton}
    </header>
    {error && <p role="alert">{error}</p>}
    {servers && !projects.length && <section className="empty">
      <div className="illustration"><FolderPlus size={38} strokeWidth={1.55}/></div>
      <h2>Add your first project</h2>
      <p>Group related servers in a project.<br/>Then add an SSH connection to get started.</p>
      {addButton}
    </section>}
    {projectForm && <ProjectForm project={projectForm==='create'?undefined:projectForm}
      close={()=>setProjectForm(undefined)} saved={project=>{
        setProjects(items=>projectForm==='create' ? [...items,project] : items.map(item=>item.id===project.id?project:item))
        refreshDirectory(n=>n+1)
        setProjectForm(undefined)
      }}/>}
    {deleting && <Modal title="Remove project?" close={()=>setDeleting(undefined)}>
      <p>Remove the empty project <strong>{deleting.name}</strong> from this Mac?</p>
      {removeError && <p role="alert">{removeError}</p>}
      <footer><button onClick={()=>setDeleting(undefined)}>Cancel</button>
        <button className="danger" onClick={()=>void removeProject(deleting)}>Remove project</button></footer>
    </Modal>}
    {servers && !!projects.length && <ServerDirectory projects={projects} servers={servers}
      key={revision}
      rename={setProjectForm} add={project=>setEditing({projectId:project.id})}
      remove={project=>{setRemoveError('');setDeleting(project)}}>{server=>{
      const {id, profile} = server
      const session = connection?.server.id === id ? connection : undefined
      const busy = session?.state === 'testing' || session?.state === 'connecting'
      return <article key={id} className="server-item"><div className="server-row">
        <div className="server-info grow">
          <ServerIcon/>
          <span className="grow"><strong>{profile.name}</strong><small>{profile.username}@{profile.host} · Port {profile.port} · {methods[profile.authentication]}{profile.alias ? ' · ' + profile.alias : ''}{profile.jumpHosts?.length ? ' · ' + profile.jumpHosts.length + (profile.jumpHosts.length === 1 ? ' hop' : ' hops') : ''}</small>
            {!!server.tags.length && <span className="tag-list">{server.tags.map(tag=><span key={tag} className="server-tag">{tag}</span>)}</span>}
          </span>
        </div>
        <div className="server-status">
          <span className="status">{busy ? (session.state === 'testing' ? 'Testing…' : 'Connecting…') : 'Disconnected'}</span>
          {session?.state === 'tested' && <small role="status">Connection test passed</small>}
        </div>
        <div className="actions server-actions">
          <button className="icon" aria-label={'Test connection to ' + profile.name} data-label="Test connection" disabled={busy} onClick={() => void connect(server, true)}><Activity/></button>
          <button className="icon connect" aria-label={'Connect ' + profile.name} data-label="Connect" disabled={busy} onClick={() => void connect(server, false)}><Plug/></button>
          <button className="icon" aria-label={'Edit ' + profile.name} data-label="Edit" onClick={() => {disconnect(); setEditing({projectId:server.projectId,server})}}><Pencil/></button>
          <button className="icon remove" aria-label={'Remove ' + profile.name} data-label="Remove" onClick={() => {disconnect(); setRemoveError(''); setRemoving(server)}}><Trash2/></button>
        </div>
      </div>
      </article>
    }}</ServerDirectory>}
    {connection && ['testing','connecting','error'].includes(connection.state) && <Modal close={disconnect} title={connection.error ? 'Connection failed' : 'Connecting…'}>
      <p>{connection.server.profile.name} · {connection.server.profile.username}@{connection.server.profile.host}</p>
      {connection.error ? <p role="alert">{connection.error}</p> : <p>Complete any sign-in requests in the Mac dialog.</p>}
      <footer><button onClick={disconnect}>{connection.error ? 'Close' : 'Cancel'}</button></footer>
    </Modal>}
    {editing && <ServerForm {...editing} projects={projects} choices={servers?.filter(item => item.id !== editing.server?.id) ?? []} close={() => setEditing(undefined)} saved={server => {
      setServers(current => !editing.server ? [...(current ?? []), server] : current?.map(item => item.id === server.id ? server : item))
      refreshDirectory(n=>n+1)
      setEditing(undefined)
    }}/>}
    {removing && <Modal title="Remove server?" close={() => setRemoving(undefined)}>
      <p>Remove <strong>{removing.profile.name}</strong> from this Mac? This leaves the remote server unchanged.</p>
      {removeError && <p role="alert">{removeError}</p>}
      <footer><button onClick={() => setRemoving(undefined)}>Cancel</button><button className="danger" onClick={() => void remove(removing)}>Remove server</button></footer>
    </Modal>}
  </>
}
