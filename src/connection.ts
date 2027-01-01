import { invoke } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'
import type { Profile, Server } from './servers'

type WorkspaceIdentity = {attempt: string; home: string; runAs?: string | null}
export type Connected = WorkspaceIdentity & {server: Server}
type Connection = Omit<Connected,"home"> & {state: 'connecting' | 'connected' | 'error'; error?: string; home?: string}

type TestResult = {state:'testing'|'passed'} | {state:'failed'; message:string}

export function useConnectionTest() {
  const [result,setResult] = useState<TestResult>()
  const active = useRef<string | undefined>(undefined)
  function cancel() {
    const attempt = active.current
    active.current = undefined
    if (attempt) void invoke('disconnect', {attempt})
  }
  useEffect(() => cancel, [])
  function reset() {
    cancel()
    setResult(undefined)
  }
  async function test(serverId:string | undefined, projectId:string, profile:Profile) {
    if (active.current) return
    const attempt = crypto.randomUUID()
    active.current = attempt
    setResult({state:'testing'})
    try {
      await invoke('connect', {attempt, serverId, testOnly:true, draft:{projectId,profile}})
      if (active.current === attempt) setResult({state:'passed'})
    } catch (reason) {
      if (active.current === attempt) setResult({state:'failed', message:String(reason)})
    } finally {
      if (active.current === attempt) active.current = undefined
    }
  }
  return {result,test,reset}
}

export function useConnection() {
  const [connection, setConnection] = useState<Connection>()
  const active = useRef<string | undefined>(undefined)
  function disconnect() {
    const id = active.current
    active.current = undefined
    setConnection(undefined)
    if (id) void invoke('disconnect', {attempt: id})
  }
  useEffect(() => () => {
    if (active.current) void invoke('disconnect', {attempt: active.current})
    active.current = undefined
  }, [])
  async function connect(server: Server) {
    if (active.current) return
    const attempt = crypto.randomUUID()
    active.current = attempt
    setConnection({server, attempt, state: 'connecting'})
    try {
      const home = await invoke<string>('connect', {attempt, serverId: server.id, testOnly:false})
      if (active.current !== attempt) {
        await invoke('disconnect', {attempt})
        return
      }
      setConnection({server, attempt, home, state: 'connected'})
    } catch (reason) {
      if (active.current !== attempt) return
      active.current = undefined
      setConnection({server, attempt, state: 'error', error: String(reason)})
    }
  }
  async function switchUser(attempt: string, username: string | null) {
    if (active.current !== attempt) throw Error('SSH session ended. Connect again.')
    const next = await invoke<WorkspaceIdentity>('switch_user', {attempt, username})
    if (active.current !== attempt) {
      await invoke('disconnect', {attempt: next.attempt})
      return
    }
    active.current = next.attempt
    setConnection(current => current?.attempt === attempt ? {...current, ...next} : current)
  }
  return {connection, connect, disconnect, switchUser}
}
