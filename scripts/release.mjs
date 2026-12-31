import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { tmpdir } from 'node:os'

const read = file => readFileSync(file,'utf8')
const json = file => JSON.parse(read(file))
const {version} = json('package.json')
const tag = 'v'+version
const settings = json('src-tauri/tauri.conf.json')
assert.match(version,/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/)
for (const found of [json('package-lock.json').version,json('package-lock.json').packages[''].version,
  settings.version,read('src-tauri/Cargo.toml').match(/^version = "([^"]+)"/m)?.[1],
  read('src-tauri/Cargo.lock').match(/name = "stage-tower"\nversion = "([^"]+)"/)?.[1]]) {
  assert.equal(found,version,'The app and lockfile versions must match.')
}
assert.equal(settings.plugins.updater.requireSignedVersion,true)
assert.equal(settings.identifier,'com.hgmlabs.deploy-tower')
const [mode,argument,output] = process.argv.slice(2)
if (mode==='--check') {
  if (argument!==undefined) assert.equal(argument,tag,'The release tag must match the app version.')
  console.log(tag)
  process.exit(0)
}
assert(mode==='--package' && argument && output, 'Use --check [tag] or --package <app> <new output directory>')
assert(process.env.TAURI_SIGNING_PRIVATE_KEY || process.env.TAURI_SIGNING_PRIVATE_KEY_PATH,'Set the Tauri signing key.')
const app = resolve(argument)
assert.equal(basename(app),'Stage Tower.app')
const out = resolve(output)
const {TAURI_SIGNING_PRIVATE_KEY,TAURI_SIGNING_PRIVATE_KEY_PATH,TAURI_SIGNING_PRIVATE_KEY_PASSWORD,...env} = process.env
const run = (program,args) => execFileSync(program,args,{env:{...env,COPYFILE_DISABLE:'1'},encoding:'utf8'}).trim()
const name = 'Stage-Tower-'+version+'-macos-arm64'
const pkg = name+'.app.tar.gz'
const zip = name+'.zip'
const verify = bundle => {
  run('/usr/bin/codesign',['--verify','--deep','--strict',bundle])
  const value = key => run('/usr/bin/plutil',['-extract',key,'raw',join(bundle,'Contents/Info.plist')])
  assert.equal(value('CFBundleShortVersionString'),version)
  assert.equal(value('CFBundleIdentifier'),settings.identifier)
  assert.equal(run('/usr/bin/lipo',['-archs',join(bundle,'Contents/MacOS/stage-tower')]),'arm64')
  for (const file of ['LICENSE','THIRD-PARTY-NOTICES.txt']) assert.equal(read(join(bundle,'Contents/Resources',file)),read(file))
}
verify(app)
run('/bin/mkdir',[out])
run('/usr/bin/ditto',['-c','-k','--keepParent',app,join(out,zip)])
const unpacked = mkdtempSync(join(tmpdir(),'stage-tower-zip-'))
try {
  run('/usr/bin/ditto',['-x','-k',join(out,zip),unpacked])
  const copy = join(unpacked,basename(app))
  verify(copy)
  run('/usr/bin/diff',['-qr',app,copy])
} finally {
  rmSync(unpacked,{recursive:true,force:true})
}
run('/usr/bin/tar',['-czf',join(out,pkg),'-C',dirname(app),basename(app)])
// Only the signer receives the secret. Never log its output or arguments containing key material.
execFileSync('node_modules/.bin/tauri',['signer','sign','--app-version',version,join(out,pkg)],{
  stdio:'ignore',env:{...env,TAURI_SIGNING_PRIVATE_KEY,TAURI_SIGNING_PRIVATE_KEY_PATH,
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD:TAURI_SIGNING_PRIVATE_KEY_PASSWORD??''}
})
const signature = read(join(out,pkg+'.sig')).trim()
assert(signature.length>0)
const url = 'https://github.com/hgmlabs/stage-tower/releases/download/'+tag+'/'+pkg
const size = statSync(join(out,pkg)).size
assert(size > 0 && size <= 128*1024*1024)
const metadata = {version,pub_date:new Date().toISOString(),platforms:{'darwin-aarch64':{signature,url,size}}}
writeFileSync(join(out,'latest.json'),JSON.stringify(metadata,null,2)+'\n')
const hashes = [zip,pkg,pkg+'.sig','latest.json'].map(file=>
  createHash('sha256').update(readFileSync(join(out,file))).digest('hex')+'  '+file)
writeFileSync(join(out,'SHA256SUMS'),hashes.join('\n')+'\n')
console.log('Prepared '+tag+' for Apple Silicon. Verify the signed update before publishing.')
