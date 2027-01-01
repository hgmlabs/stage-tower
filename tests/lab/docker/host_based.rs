// Compile the app's enterprise SSH configuration and preflight in a disposable
// Linux client. Only the Tauri storage alias and option adapter are local.
mod storage {
    pub type Result<T> = std::result::Result<T, String>;
}
mod client {
    pub fn option(command: &mut std::process::Command, value: &str) {
        command.args(["-o", value]);
    }
}
#[allow(dead_code)]
mod enterprise;
mod preflight;

fn main() {
    let mut ssh = std::process::Command::new("/usr/bin/ssh");
    ssh.args(["-F", "/dev/null", "-T", "-p", "2206"]);
    if std::env::args().nth(1).as_deref() == Some("unconfigured") {
        let error = enterprise::host_based(&mut ssh).unwrap_err();
        assert!(error.contains("system host key"));
        return;
    }
    enterprise::host_based(&mut ssh).expect("Host-based SSH prerequisites");
    let result = ssh
        .args([
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=5",
            "--",
            "lab@tower-lab",
            "test -z \"$SSH_AUTH_SOCK$KRB5CCNAME\" && id -un && pwd",
        ])
        .output()
        .expect("SSH client");
    match std::env::args().nth(1).as_deref() {
        Some("trusted") => {
            assert!(result.status.success(), "Trusted host login failed");
            assert_eq!(result.stdout, b"lab\n/home/lab\n");
        }
        Some("untrusted") => {
            assert_eq!(result.status.code(), Some(255));
            assert!(
                String::from_utf8_lossy(&result.stderr).contains("Permission denied (hostbased)")
            );
        }
        _ => panic!("Choose trusted or untrusted"),
    }
}
