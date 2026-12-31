type Row = {kind:'hunk'|'context'|'addition'|'deletion'|'note';text:string;old?:number;next?:number}

function lines(text:string) {
  const rows:Row[]=[]
  let inHunk=false
  let before=0
  let after=0
  for(const line of text.replace(/\n$/,'').split('\n')){
    if(line.startsWith('diff --git '))inHunk=false
    const hunk=/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line)
    if(hunk){
      inHunk=true
      before=Number(hunk[1])
      after=Number(hunk[2])
      rows.push({kind:'hunk',text:line})
      continue
    }
    if(!inHunk)continue
    if(line.startsWith('+'))rows.push({kind:'addition',text:line,next:after++})
    if(line.startsWith('-'))rows.push({kind:'deletion',text:line,old:before++})
    if(line.startsWith(' '))rows.push({kind:'context',text:line,old:before++,next:after++})
    if(line.startsWith('\\'))rows.push({kind:'note',text:line})
  }
  return rows
}

export function FileDiff({text}:{text:string}) {
  const rows=lines(text)
  if(!rows.length)return <div className="diff-note">No text changes.<pre>{text}</pre></div>
  return <div className="diff-scroll" tabIndex={0} aria-label="Unified diff">
    <div className="diff-lines">
      {rows.map((row,index)=><div key={index} className={row.kind}>
        <span aria-hidden="true">{row.old}</span><span aria-hidden="true">{row.next}</span><code>{row.text}</code>
      </div>)}
    </div>
  </div>
}
