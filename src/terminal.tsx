import { invoke } from '@tauri-apps/api/core'
import { createContext, useLayoutEffect, useRef, useState, type PointerEvent } from 'react'
import { LoaderCircle } from 'lucide-react'

export const TerminalOpen = createContext(false)
const minimumHeight = 152

function bounds(area: HTMLElement) {
  const {x, y, width, height} = area.getBoundingClientRect()
  return {x, y, width, height}
}

type Props = {attempt: string; id: string; hidden: boolean}

// The web view controls geometry only. Keystrokes, clipboard and PTY output
// go directly between the AppKit surface and its private SSH channel.
export function Terminal({attempt, id, hidden}: Props) {
  const dock = useRef<HTMLDivElement>(null)
  const panel = useRef<HTMLElement>(null)
  const drag = useRef<{pointer: number; start: number; height: number} | null>(null)
  const [height, setHeight] = useState<number>()
  const [available, setAvailable] = useState(0)
  const [error, setError] = useState('')
  const [ready, setReady] = useState(false)

  // Only the lifetime of this terminal owns the SSH channel. Visibility can
  // change even while the server is still opening the shell.
  useLayoutEffect(() => {
    let active = true
    const close = () => invoke('close_terminal', {attempt, id})
    void invoke('open_terminal', {attempt, id, bounds: bounds(panel.current!)}).then(() => {
      if (!active) return close()
      setReady(true)
    }).catch(reason => {if (active) setError(String(reason))})
    return () => {
      active = false
      void close().catch(() => {})
    }
  }, [attempt, id])

  useLayoutEffect(() => {
    const area = panel.current!
    const parent = dock.current!.parentElement!
    let active = true
    function sync() {
      if (!active) return
      const frame = bounds(area)
      if (!hidden) setAvailable(parent.clientHeight)
      if (!ready) return
      // A web dialog can also temporarily collapse the dock. AppKit sits
      // above the web view, so a zero-sized panel must hide the native view.
      const visible = !hidden && frame.width >= 64 && frame.height >= 48
      void invoke('resize_terminal', {id, bounds: visible ? frame : null})
        .catch(reason => {if (active) setError(String(reason))})
    }
    sync()
    const observer = new ResizeObserver(sync)
    if (!hidden) {
      observer.observe(area)
      observer.observe(parent)
    } else drag.current = null
    return () => {
      active = false
      observer.disconnect()
    }
  }, [id, ready, hidden])

  function resize(next: number) {
    const max = dock.current!.parentElement!.clientHeight
    setHeight(next >= max ? undefined : Math.max(minimumHeight, Math.round(next)))
  }
  function start(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0 || !event.isPrimary) return
    event.currentTarget.setPointerCapture(event.pointerId)
    drag.current = {pointer: event.pointerId, start: event.clientY, height: dock.current!.clientHeight}
  }
  function move(event: PointerEvent<HTMLDivElement>) {
    const from = drag.current
    if (from?.pointer === event.pointerId) resize(from.height + from.start - event.clientY)
  }

  const current = Math.min(height ?? available, available)
  return <div className="terminal-dock" ref={dock} hidden={hidden} style={{height: height ?? '100%', minHeight: 'min(100%, '+minimumHeight+'px)'}}>
    <div role="separator" aria-label="Terminal height" aria-controls="server-terminal" aria-orientation="horizontal"
      aria-valuemin={Math.min(minimumHeight, available)} aria-valuemax={available} aria-valuenow={current}
      aria-valuetext={current+' pixels'} tabIndex={0} className="terminal-grip"
      title="Drag to resize the terminal. Double-click to toggle full height."
      onPointerDown={start} onPointerMove={move}
      onPointerUp={event => {move(event); drag.current = null}}
      onLostPointerCapture={() => {drag.current = null}} onPointerCancel={() => {drag.current = null}}
      onDoubleClick={() => resize(current === available ? available / 2 : available)}
      onKeyDown={event => {
        switch (event.key) {
          case 'ArrowUp': resize(current + 24); break
          case 'ArrowDown': resize(current - 24); break
          case 'Home': resize(minimumHeight); break
          case 'End': resize(available); break
          default: return
        }
        event.preventDefault()
      }}/>
    <section className="terminal" id="server-terminal" ref={panel} aria-label="Server terminal">
      {error && <p role="alert">{error}</p>}
      {!ready && !error && <p className="loading" role="status"><LoaderCircle/>Opening remote terminal…</p>}
    </section>
  </div>
}
