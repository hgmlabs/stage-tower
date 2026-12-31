import { useState, type ReactNode } from 'react'
import { Check, Folder, Pencil, Plus, Search, Tags, Trash2 } from 'lucide-react'
import type { Project, Server } from './servers'

type Props = {
  projects:Project[]
  servers:Server[]
  add:(project:Project)=>void
  rename:(project:Project)=>void
  remove:(project:Project)=>void
  children:(server:Server)=>ReactNode
}

function availableTags(servers:Server[]) {
  const labels = new Map<string,string>()
  for (const server of servers) {
    for (const label of server.tags) {
      const key = label.toLowerCase()
      if (!labels.has(key)) labels.set(key,label)
    }
  }
  return [...labels].sort((a,b)=>a[0].localeCompare(b[0]))
}

function matches(server:Server, project:Project, terms:string[], tags:string[]) {
  const labels = server.tags.map(tag=>tag.toLowerCase())
  if (!tags.every(tag=>labels.includes(tag))) return false
  const {name,username,host,port,alias} = server.profile
  const text = [project.name,name,username+'@'+host,port,alias,...labels].join(' ').toLowerCase()
  return terms.every(term=>text.includes(term))
}

export function ServerDirectory({projects,servers,add,rename,remove,children}:Props) {
  const [query,setQuery] = useState('')
  const [scope,setScope] = useState('')
  const [tags,setTags] = useState<string[]>([])
  const labels = availableTags(servers)
  const terms = query.toLowerCase().trim().split(/\s+/).filter(Boolean)
  const searching = !!(terms.length || tags.length)
  function toggle(key:string) {
    setTags(items=>items.includes(key) ? items.filter(item=>item!==key) : [...items,key])
  }
  function clear() {
    setTags([])
    setScope('')
    setQuery('')
  }
  const groups = projects.filter(project=>!scope || scope===project.id).map(project=>{
    const members = servers.filter(server=>server.projectId===project.id)
    const visible = members.filter(item=>matches(item,project,terms,tags))
    return {project,members,visible}
  }).filter(group=>!searching || group.visible.length)
  const count = groups.reduce((sum,group)=>sum+group.visible.length,0)

  return <>
    {!!servers.length && <div className="server-filters" role="search" aria-label="Filter servers">
      <div className="actions">
        <label className="search-servers grow">
          <Search/>
          <input type="search" aria-label="Search servers" placeholder="Search servers, users, hosts or tags"
            value={query} onChange={event=>setQuery(event.target.value)}/>
        </label>
        <select aria-label="Filter by project" value={scope} onChange={event=>setScope(event.target.value)}>
          <option value="">All projects</option>
          {projects.map(project=><option key={project.id} value={project.id}>{project.name}</option>)}
        </select>
        {(searching || scope) && <button className="clear-servers" onClick={clear}>Clear filters</button>}
      </div>
      {!!labels.length && <div className="tag-list" role="group" aria-label="Match all selected tags">
        <span><Tags/>Tags</span>
        {labels.map(([key,label])=><button key={key} aria-pressed={tags.includes(key)}
          onClick={()=>toggle(key)} className="server-tag">{tags.includes(key) && <Check/>}{label}</button>)}
        {tags.length>1 && <small>All selected tags</small>}
      </div>}
      {(searching || scope) && <p role="status" className="hint">Showing {count} of {servers.length} servers</p>}
    </div>}
    {!groups.length && <div className="panel no-servers"><h2>No matching servers</h2>
      <p>Change the search or clear the filters to see all servers.</p></div>}
    {groups.map(({project,members,visible})=><section className="panel servers" key={project.id} aria-label={project.name}>
      <header className="project-heading">
        <Folder/><h2>{project.name}</h2><span className="project-count">{visible.length}</span>
        <button onClick={()=>add(project)}><Plus/>Add server</button>
        <button className="icon" aria-label={'Rename project '+project.name} title="Rename project"
          onClick={()=>rename(project)}><Pencil/></button>
        <button className="icon" aria-label={'Remove project '+project.name}
          title={members.length?'Move all servers out of this project first.':'Remove project'}
          disabled={!!members.length} onClick={()=>remove(project)}><Trash2/></button>
      </header>
      {!members.length && <p className="no-servers">No servers in this project yet.</p>}
      {visible.map(children)}
    </section>)}
  </>
}
