use super::{Channel, Sessions, NO_SESSION};
use crate::{remote::terminal::Pipes, storage::Result};
use serde::Deserialize;
use std::{
    ffi::{c_char, c_void, CString},
    os::fd::IntoRawFd,
    sync::{atomic::AtomicBool, mpsc, Arc},
};
use tauri::{Manager, WebviewWindow};
use uuid::Uuid;

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
#[repr(C)]
pub struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Bounds {
    pub fn validate(self) -> Result<()> {
        if !(0.0..=16384.0).contains(&self.x)
            || !(0.0..=16384.0).contains(&self.y)
            || !(64.0..=16384.0).contains(&self.width)
            || !(48.0..=16384.0).contains(&self.height)
        {
            return Err("Invalid terminal dimensions.".into());
        }
        Ok(())
    }
}

unsafe extern "C" {
    fn towerTerminalAttach(
        window: *mut c_void,
        id: *const c_char,
        frame: Bounds,
        input: i32,
        output: i32,
    ) -> bool;
    fn towerTerminalResize(id: *const c_char, frame: Bounds);
    fn towerTerminalHide(id: *const c_char);
    fn towerTerminalRemove(id: *const c_char);
}

fn token(id: Uuid) -> CString {
    CString::new(id.to_string()).expect("UUID contains only hexadecimal digits and dashes")
}

pub fn remove(id: Uuid) {
    unsafe { towerTerminalRemove(token(id).as_ptr()) }
}

pub fn resize(id: Uuid, bounds: Option<Bounds>) {
    let id = token(id);
    unsafe {
        match bounds {
            Some(frame) => towerTerminalResize(id.as_ptr(), frame),
            None => towerTerminalHide(id.as_ptr()),
        }
    }
}

pub fn attach(
    window: WebviewWindow,
    attempt: Uuid,
    id: Uuid,
    bounds: Bounds,
    channel: Channel,
    pipes: Pipes,
    cancel: Arc<AtomicBool>,
) -> Result<()> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let host = window.clone();
    window
        .run_on_main_thread(move || {
            let result = (|| {
                let handle = host.ns_window().map_err(|_| NO_SESSION)?;
                let state = host.state::<Sessions>();
                let mut sessions = state.0.lock().map_err(|_| NO_SESSION)?;
                let shell = sessions
                    .get_mut(&attempt)
                    .and_then(|item| item.shell.as_mut())
                    .filter(|s| s.id == id && Arc::ptr_eq(&s.cancel, &cancel))
                    .ok_or(NO_SESSION)?;
                // AppKit consumes both descriptors even if initialization fails.
                let attached = unsafe {
                    towerTerminalAttach(
                        handle,
                        token(id).as_ptr(),
                        bounds,
                        pipes.0.into_raw_fd(),
                        pipes.1.into_raw_fd(),
                    )
                };
                if !attached {
                    return Err("Cannot start the native terminal view.".to_owned());
                }
                shell.channel = Some(channel);
                Ok(())
            })();
            let _ = sender.send(result);
        })
        .map_err(|_| NO_SESSION)?;
    receiver.recv().map_err(|_| NO_SESSION)?
}
