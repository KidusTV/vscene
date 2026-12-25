//! Named pipe control API. Only the current user (and the system) can connect.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use vscene_core::protocol::{self, Outcome, Request, Response, MAX_MESSAGE};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::Shared;

fn user_sid() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // TOKEN_USER is followed by the SID it points to; u64 keeps the buffer aligned.
        let mut buf = [0u64; 32];
        let mut len = 0;
        let r =
            GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut len);
        let _ = CloseHandle(token);
        r?;
        let user = &*buf.as_ptr().cast::<TOKEN_USER>();
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s)?;
        let sid = s.to_string();
        LocalFree(Some(HLOCAL(s.0.cast())));
        Ok(sid?)
    }
}

pub fn name() -> Result<String> {
    Ok(format!(r"\\.\pipe\vscene-{}", user_sid()?))
}

fn create(first: bool) -> Result<HANDLE> {
    let sid = user_sid()?;
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;SY)(A;;GA;;;{sid})"));
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        let mut mode = PIPE_ACCESS_DUPLEX;
        if first {
            // Fails if another process already owns the name.
            mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        let h = CreateNamedPipeW(
            &HSTRING::from(name()?),
            mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            8,
            65536,
            65536,
            0,
            Some(&sa),
        );
        let error = GetLastError();
        LocalFree(Some(HLOCAL(sd.0)));
        ensure!(!h.is_invalid(), "creating the control pipe: {}", error.to_hresult().message());
        Ok(h)
    }
}

/// Starts serving in the background. Fails if vscene is already running for this user.
pub fn serve(shared: Arc<Shared>) -> Result<()> {
    let mut next = create(true)?.0 as isize;
    std::thread::Builder::new().name("vscene-pipe".into()).spawn(move || loop {
        let handle = HANDLE(next as *mut _);
        let connected = unsafe { ConnectNamedPipe(handle, None) };
        let ok = connected.is_ok() || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        // Owns the handle from here on.
        let file = unsafe { File::from_raw_handle(handle.0) };
        next = loop {
            match create(false) {
                Ok(h) => break h.0 as isize,
                // All instances are busy.
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        if ok {
            let shared = shared.clone();
            let _ = std::thread::Builder::new().name("vscene-client".into()).spawn(move || {
                let _ = client(&shared, file);
            });
        }
    })?;
    Ok(())
}

fn client(shared: &Arc<Shared>, file: File) -> Result<()> {
    let mut writer = file.try_clone()?;
    let mut reader = BufReader::new(file);
    loop {
        let mut line = Vec::new();
        reader.by_ref().take(MAX_MESSAGE).read_until(b'\n', &mut line)?;
        if line.is_empty() {
            return Ok(());
        }
        let too_long = line.last() != Some(&b'\n') && line.len() as u64 == MAX_MESSAGE;
        writer.write_all(&protocol::serve(&line, |command, payload| {
            ensure!(!too_long, "message too long");
            shared.execute(command, payload)
        }))?;
        if too_long {
            return Ok(());
        }
    }
}

/// Sends one command to the running engine.
pub fn request(command: &str, payload: Value) -> Result<Value> {
    let path = name()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut file = loop {
        match File::options().read(true).write(true).open(&path) {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!("vscene is not running"),
            Err(e) => return Err(e).context("connecting to vscene"),
        }
    };
    let mut line = serde_json::to_vec(&Request::new(command, payload))?;
    line.push(b'\n');
    file.write_all(&line)?;
    let mut answer = Vec::new();
    BufReader::new(file).read_until(b'\n', &mut answer)?;
    let response: Response = serde_json::from_slice(&answer).context("invalid answer from vscene")?;
    match response.outcome {
        Outcome::Ok { result } => Ok(result),
        Outcome::Error { error } => bail!("{error}"),
    }
}
