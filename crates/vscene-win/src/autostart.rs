//! Start at sign-in through the current user's `Run` registry key.

use anyhow::Result;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("vscene");

pub fn set(enabled: bool) -> Result<()> {
    unsafe {
        if enabled {
            let command = HSTRING::from(format!("\"{}\" --minimized", std::env::current_exe()?.display()));
            let bytes = (command.len() + 1) * 2;
            RegSetKeyValueW(HKEY_CURRENT_USER, KEY, VALUE, REG_SZ.0, Some(command.as_ptr().cast()), bytes as u32)
                .ok()?;
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, VALUE);
            if r != ERROR_FILE_NOT_FOUND {
                r.ok()?;
            }
        }
    }
    Ok(())
}
