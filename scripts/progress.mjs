// Check the actual plan UI, including testLinks, without writing to browser storage.
import { readFileSync, writeFileSync, existsSync } from 'node:fs'
import { JSDOM } from 'jsdom'
import assert from 'node:assert/strict'

const source = new URL('../plan/implementation-plan.html', import.meta.url)
const original = readFileSync(source, 'utf8')
function load(html) {
  const dom = new JSDOM(html, { url: 'https://local.invalid/plan', runScripts: 'dangerously' })
  const doc = dom.window.document
  const progress = doc.getElementById('task-progress').textContent
  const records = JSON.parse(progress)
  const tasks = [...doc.querySelectorAll('details.ticket')]
  const tests = [...doc.querySelectorAll('#tests tbody tr')]
  assert.equal(tasks.length, 26)
  assert.equal(tests.length, 26)
  assert.deepEqual(Object.keys(records).sort(), [...tasks, ...tests].map(item => item.id).sort())
  const counters = ['count', 'percent', 'testcount', 'next'].map(id => doc.getElementById(id).textContent)
  const review = tasks.filter(item => item.querySelector('.state').textContent === 'Review')
  assert.equal(counters[0], tasks.filter(task => task.querySelector('.state').textContent === 'Verified').length + ' of 26 verified')
  assert.equal(counters[2].split(' · ')[0], tests.filter(test => records[test.id].status === 'Passed' && records[test.id].evidence).length + ' of 26 passed')
  return {dom, doc, progress, records, tasks, counters, review}
}

const state = load(original)
const [id, status, note] = process.argv.slice(2)
if (id) {
  const { records, progress, doc } = state
  assert(Object.hasOwn(records, id))
  const item = doc.getElementById(id)
  const task = id.startsWith('DT-')
  assert([...item.querySelector('select').options].some(option => option.value === status))
  if (task && status === 'Active') {
    assert(!item.querySelector('select').options[1].disabled, item.querySelector('.why').textContent)
    assert(!state.tasks.find(other => other.id !== id && records[other.id].status === 'Active'))
  }
  if (!['Pending','Active'].includes(status) || note) {
    assert(note?.trim(), 'Enter the result, steps and evidence file')
    const path = note.split(' ').at(-1)
    assert(path.startsWith('evidence/') && existsSync(path), 'End with the evidence path')
  }
  records[id] = {status, evidence: note ? new Date().toISOString().slice(0,10) + ' UTC · ' + note : ''}
  const rows = Object.keys(records).map(key => '  "' + key + '": ' + JSON.stringify(records[key]).replaceAll('<', '\\u003c'))
  const updated = original.replace(progress, () => '\n{\n' + rows.join(',\n') + '\n}\n')
  const check = load(updated)
  if (task && status === 'Verified') assert.equal(check.doc.getElementById(id).querySelector('.state').textContent,'Verified', check.doc.getElementById(id).querySelector('.why').textContent)
  assert.equal(readFileSync(source, 'utf8'), original)
  writeFileSync(source, updated)
  check.dom.window.close()
}
state.dom.window.close()
const current = load(readFileSync(source, 'utf8'))
console.log(current.counters.join(' | '))
for (const task of current.review) console.log('Review', task.id, task.querySelector('.why').textContent)
console.log('Blocked tasks', current.tasks.filter(task => current.records[task.id].status === 'Blocked').map(task => task.id).join(', ') || 'none')
current.dom.window.close()
