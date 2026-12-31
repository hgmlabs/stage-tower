use super::*;
use crate::remote::terminal::{Channel, Pipes, Request};
use std::{
    io::{Read, Write},
    os::fd::AsRawFd,
    process::{ChildStdin, ChildStdout},
};

fn start(master: &Master, name: Option<&str>) -> Result<(Channel, Pipes)> {
    let request = Request {
        socket: master.socket(),
        switched: name.map(str::to_owned),
        folder: None,
    };
    request.open(
        "lab",
        &dialog::Limits {
            cancel: &AtomicBool::new(false),
            deadline: Instant::now() + Duration::from_secs(12),
        },
        |user| {
            assert_eq!(user, "lab");
            assert_eq!(name, Some("alternate"));
            Ok(fixture_password())
        },
    )
}

fn resize(input: &mut ChildStdin, cols: u16, rows: u16) {
    input.write_all(&[0; 4]).unwrap();
    input.write_all(&cols.to_be_bytes()).unwrap();
    input.write_all(&rows.to_be_bytes()).unwrap();
}

fn send(input: &mut ChildStdin, data: &[u8]) {
    input.write_all(&(data.len() as u32).to_be_bytes()).unwrap();
    input.write_all(data).unwrap();
}

fn expect(output: &mut ChildStdout, expected: &[u8]) {
    let mut received = Vec::new();
    let mut bytes = [0; 4096];
    let mut fd = libc::pollfd {
        fd: output.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && received.len() < 128 * 1024 {
        if unsafe { libc::poll(&mut fd, 1, 200) } <= 0 {
            continue;
        }
        let count = output.read(&mut bytes).unwrap();
        if count == 0 {
            break;
        }
        received.extend_from_slice(&bytes[..count]);
        if received
            .windows(expected.len())
            .any(|part| part == expected)
        {
            return;
        }
    }
    panic!("Terminal did not produce the expected marker. Output withheld.");
}

#[test]
#[ignore = "requires the disposable SSH lab"]
fn t02_terminal_login_resize_interrupt_exit_and_reuse() {
    let master = login(&fixture(), &lab().join("known_hosts")).unwrap();
    let (channel, (mut input, mut output)) = start(&master, None).unwrap();
    resize(&mut input, 87, 25);
    send(&mut input, b"test -t 0 && test -t 1 && printf 'PTY=%s/%s/%s/%s\\n' \"$(id -un)\" \"$PWD\" \"$TERM\" \"$(stty size)\"\r");
    expect(&mut output, b"PTY=lab//home/lab/xterm-256color/25 87");
    resize(&mut input, 113, 41);
    send(&mut input, b"printf 'SIZE=%s\\n' \"$(stty size)\"\r");
    expect(&mut output, b"SIZE=41 113");
    send(&mut input, b"printf 'TEST=%s\\n' waiting; sleep 20\r");
    expect(&mut output, b"TEST=waiting");
    send(&mut input, &[3]);
    send(&mut input, b"printf 'TEST=%s\\n' interrupted; exit\r");
    expect(&mut output, b"TEST=interrupted");
    drop(channel);
    let (channel, (mut input, mut output)) = start(&master, None).unwrap();
    resize(&mut input, 80, 24);
    send(&mut input, b"printf 'REOPEN=%s\\n' \"$USER\"\r");
    expect(&mut output, b"REOPEN=lab");
    drop(channel);
}

#[test]
#[ignore = "requires disposable SSH lab prepared with --switch-users"]
fn t02_terminal_respects_active_user_and_rejects_nologin() {
    let master = login(&fixture(), &lab().join("known_hosts")).unwrap();
    let denied = start(&master, Some("deployer")).err().unwrap();
    assert!(denied.contains("interactive login shell"));
    let (channel, (mut input, mut output)) = start(&master, Some("alternate")).unwrap();
    resize(&mut input, 90, 30);
    send(
        &mut input,
        b"printf 'ACCOUNT=%s/%s/%s\\n' \"$(id -un)\" \"$PWD\" \"$(stty size)\"\r",
    );
    expect(&mut output, b"ACCOUNT=alternate//home/alternate/30 90");
    drop(channel);
    assert!(master.socket().exists());
}

#[test]
#[ignore = "requires the disposable SSH lab"]
fn t02_terminal_allows_browsing_but_blocks_deployment_and_user_switch() {
    let master = login(&fixture(), &lab().join("known_hosts")).unwrap();
    let sessions = Sessions::default();
    let attempt = Uuid::new_v4();
    let cancel = sessions.start(Uuid::new_v4(), attempt).unwrap();
    sessions.finish(attempt, master, &cancel).unwrap();
    sessions
        .draft(attempt, |draft| {
            let revision = draft.reset()?;
            draft.select(revision, "/home/lab".into())
        })
        .unwrap();
    let id = Uuid::new_v4();
    let busy = sessions.target(attempt).unwrap();
    assert!(sessions.reserve_shell(attempt, id).is_err());
    drop(busy);
    let guard = sessions.deployment_target(attempt).unwrap();
    assert!(sessions.reserve_shell(attempt, id).is_err());
    drop(guard);
    let (request, canceled) = sessions.reserve_shell(attempt, id).unwrap();
    assert_eq!(request.folder.as_deref(), Some("/home/lab"));
    sessions
        .draft(attempt, |draft| draft.check_folder("/home/lab"))
        .unwrap();
    let folder: crate::remote::Directory = sessions
        .target(attempt)
        .unwrap()
        .execute(
            &crate::remote::Request::Browse {
                path: "/home/lab".into(),
            },
            Duration::from_secs(10),
            |_| Err("Unexpected server event.".into()),
        )
        .unwrap();
    assert_eq!(folder.path, "/home/lab");
    assert!(sessions.deployment_target(attempt).is_err());
    assert!(sessions.begin_change(attempt).is_err());
    assert!(sessions.reserve_shell(attempt, Uuid::new_v4()).is_err());
    sessions.release_shell(attempt, Uuid::new_v4()).unwrap();
    assert!(!canceled.load(Ordering::Acquire));
    assert!(sessions.deployment_target(attempt).is_err());
    sessions.release_shell(attempt, id).unwrap();
    assert!(canceled.load(Ordering::Acquire));
    assert!(sessions.deployment_target(attempt).is_ok());
    let (_, canceled) = sessions.reserve_shell(attempt, Uuid::new_v4()).unwrap();
    sessions.close(attempt).unwrap();
    assert!(canceled.load(Ordering::Acquire));
}
