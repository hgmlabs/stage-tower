import { invoke } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'
import type { Server } from './servers'

type WorkspaceIdentity = {attempt: string; home: string; runAs?: string | null}
export type Connected = WorkspaceIdentity & {server: Server}
type Connection = Omit<Connected,"home"> & {state: 'connecting' | 'testing' | 'connected' | 'tested' | 'error'; error?: string; home?: string}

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
  async function connect(server: Server, testOnly: boolean) {
    disconnect()
    const attempt = crypto.randomUUID()
    active.current = attempt
    setConnection({server, attempt, state: testOnly ? 'testing' : 'connecting'})
    try {
      const home = await invoke<string | undefined>('connect', {attempt, serverId: server.id, testOnly})
      if (active.current !== attempt) {
        await invoke('disconnect', {attempt})
        return
      }
      if (testOnly) active.current = undefined
      setConnection({server, attempt, home, state: testOnly ? 'tested' : 'connected'})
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
