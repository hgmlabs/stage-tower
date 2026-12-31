use crate::storage::Result;
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn output(command: &mut Command) -> Result<(bool, String)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("LC_ALL", "C")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .spawn()
        .map_err(|_| "Required system utility is missing.")?;
    let stdout = child.stdout.take().ok_or("Cannot read provider result.")?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(1024 * 1024).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            let bytes = reader
                .join()
                .ok()
                .and_then(|value| value.ok())
                .ok_or("Cannot read provider result.")?;
            if bytes.len() >= 1024 * 1024 {
                return Err("Provider response too large.".into());
            }
            return Ok((
                status.success(),
                String::from_utf8_lossy(&bytes).into_owned(),
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("The system authentication provider did not respond.".into())
}
