use super::prompts::Prompt;
use std::{
    ffi::CString,
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    process::ExitCode,
    time::Duration,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use zeroize::Zeroizing;

unsafe extern "C" {
    fn towerPeer(socket: i32, ssh: i32, expected: *const libc::c_char) -> bool;
    fn towerSecret(
        title: *const libc::c_char,
        message: *const libc::c_char,
        remember: bool,
        response: *mut libc::c_char,
        capacity: usize,
        expired: extern "C" fn(*const libc::c_void) -> bool,
        context: *const libc::c_void,
    ) -> i32;
    fn towerTouch(
        title: *const libc::c_char,
        expired: extern "C" fn(*const libc::c_void) -> bool,
        context: *const libc::c_void,
    ) -> bool;
    fn towerTrust(
        title: *const libc::c_char,
        fingerprint: *const libc::c_char,
        expired: extern "C" fn(*const libc::c_void) -> bool,
        context: *const libc::c_void,
    ) -> bool;
}

pub fn from_child(stream: &UnixStream, process: u32) -> bool {
    let Ok(path) =
        super::client::executable().and_then(|path| path.canonicalize().map_err(|e| e.to_string()))
    else {
        return false;
    };
    let Ok(expected) = CString::new(path.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    // The descriptor stays open during the identity check.
    unsafe { towerPeer(stream.as_raw_fd(), process as i32, expected.as_ptr()) }
}

pub struct Limits<'a> {
    pub deadline: Instant,
    pub cancel: &'a AtomicBool,
}

extern "C" fn expired(pointer: *const libc::c_void) -> bool {
    // AppKit invokes this callback only while the blocking prompt call borrows Limits.
    let limits = unsafe { &*pointer.cast::<Limits>() };
    limits.cancel.load(Ordering::Acquire) || Instant::now() >= limits.deadline
}

pub fn trust(title: &str, message: &str, limits: &Limits) -> bool {
    let (Ok(title), Ok(message)) = (CString::new(title), CString::new(message)) else {
        return false;
    };
    unsafe {
        towerTrust(
            title.as_ptr(),
            message.as_ptr(),
            expired,
            std::ptr::from_ref(limits).cast(),
        )
    }
}

fn answer(stream: &mut UnixStream, prompt: Prompt) -> Option<()> {
    if !unsafe { towerPeer(stream.as_raw_fd(), 0, std::ptr::null()) } {
        return None;
    }
    stream
        .set_read_timeout(Some(Duration::from_secs(310)))
        .ok()?;
    serde_json::to_writer(&mut *stream, &prompt).ok()?;
    stream.write_all(b"\n").ok()?;
    let mut bytes = Zeroizing::new(Vec::new());
    stream.take(8193).read_to_end(&mut bytes).ok()?;
    if bytes.last() != Some(&b'\n') || bytes.len() > 8192 {
        return None;
    }
    std::io::stdout().write_all(&bytes).ok()
}

pub fn helper() -> ExitCode {
    let Some(path) = std::env::var_os(super::prompts::SOCKET) else {
        return ExitCode::FAILURE;
    };
    let Ok(mut stream) = UnixStream::connect(path) else {
        return ExitCode::FAILURE;
    };
    let prompt = Prompt {
        text: std::env::args_os()
            .nth(1)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        kind: std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default(),
    };
    if answer(&mut stream, prompt).is_some() {
        return ExitCode::SUCCESS;
    }
    ExitCode::FAILURE
}

pub fn secret(
    title: &str,
    message: &str,
    remember: bool,
    limits: &Limits,
) -> super::prompts::Action {
    use super::prompts::Action;
    let (Ok(title), Ok(message)) = (CString::new(title), CString::new(message)) else {
        return Action::Reject;
    };
    let mut response = Zeroizing::new(vec![0_u8; 1024]);
    let result = unsafe {
        towerSecret(
            title.as_ptr(),
            message.as_ptr(),
            remember,
            response.as_mut_ptr().cast(),
            response.len(),
            expired,
            std::ptr::from_ref(limits).cast(),
        )
    };
    if result < 1 {
        return Action::Reject;
    }
    let end = response
        .iter()
        .position(|c| *c == 0)
        .unwrap_or(response.len());
    response.truncate(end);
    Action::Secret(response, result == 2)
}

struct Presence<'a> {
    limits: &'a Limits<'a>,
    socket: i32,
}

extern "C" fn touch_done(pointer: *const libc::c_void) -> bool {
    let state = unsafe { &*pointer.cast::<Presence>() };
    let mut byte = 0u8;
    let closed = unsafe {
        libc::recv(
            state.socket,
            std::ptr::from_mut(&mut byte).cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        ) == 0
    };
    closed || expired(std::ptr::from_ref(state.limits).cast())
}

pub fn touch(account: &str, stream: &UnixStream, limits: &Limits) -> bool {
    let Ok(title) = CString::new(format!("Verify {account}")) else {
        return false;
    };
    let state = Presence {
        limits,
        socket: stream.as_raw_fd(),
    };
    unsafe {
        towerTouch(
            title.as_ptr(),
            touch_done,
            std::ptr::from_ref(&state).cast(),
        )
    }
}
