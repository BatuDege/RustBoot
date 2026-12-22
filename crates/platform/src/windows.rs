use super::*;
use std::{
    io::Error,
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Security::*,
        System::{Threading::*, WindowsProgramming::*},
        UI::Shell::ShellExecuteW,
    },
    core::w,
};
const GLOBAL: *const u16 = w!("{8be4df61-93ca-11d2-aa0d-00e098032b8c}");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn init() -> R<()> {
    // All token handles are local to the elevated one-shot process.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            return Err(Error::last_os_error().into());
        }
        let mut p: TOKEN_PRIVILEGES = std::mem::zeroed();
        p.PrivilegeCount = 1;
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let ok = LookupPrivilegeValueW(
            null(),
            w!("SeSystemEnvironmentPrivilege"),
            &mut p.Privileges[0].Luid,
        ) != 0
            && AdjustTokenPrivileges(token, 0, &p, 0, null_mut(), null_mut()) != 0;
        let code = GetLastError();
        CloseHandle(token);
        if !ok || code != 0 {
            return Err(Error::from_raw_os_error(code as i32).into());
        }
    }
    Ok(())
}
pub fn read(name: &str) -> R<Option<Vec<u8>>> {
    let mut buf = vec![0; 65536];
    let n = unsafe {
        GetFirmwareEnvironmentVariableW(
            wide(name).as_ptr(),
            GLOBAL,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
        )
    };
    if n == 0 {
        let e = Error::last_os_error();
        if e.raw_os_error() == Some(203) {
            return Ok(None);
        }
        return Err(e.into());
    }
    buf.truncate(n as usize);
    Ok(Some(buf))
}
pub fn write(name: &str, data: &[u8]) -> R<()> {
    if unsafe {
        SetFirmwareEnvironmentVariableW(
            wide(name).as_ptr(),
            GLOBAL,
            data.as_ptr().cast(),
            data.len() as u32,
        )
    } == 0
    {
        return Err(Error::last_os_error().into());
    }
    Ok(())
}
pub fn mount(id: &str) -> R<Esp> {
    let code = format!(
        r#"$ErrorActionPreference='Stop'; Get-Partition | Where-Object {{ $_.Guid -and ([guid]$_.Guid).ToString() -eq '{id}' -and $_.GptType -eq '{{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}}' }} | ForEach-Object {{ $_.AccessPaths }} | Where-Object {{ $_.StartsWith('\\?\Volume{{') }}"#
    );
    let path = command(
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &code],
    )?;
    if path.lines().count() != 1 || !path.starts_with(r"\\?\Volume{") {
        return Err("EFI-Partition nicht verfügbar".into());
    }
    Ok(Esp(path.into(), false))
}
pub fn unmount(_: &Esp) {}
pub fn reboot() -> R<()> {
    command(r"C:\Windows\System32\shutdown.exe", &["/r", "/t", "0"])?;
    Ok(())
}
pub fn elevate(port: u16, token: &str) -> R<()> {
    let exe: Vec<_> = sibling("helper.exe")?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    if unsafe {
        ShellExecuteW(
            null_mut(),
            w!("runas"),
            exe.as_ptr(),
            wide(&format!("{port} {token}")).as_ptr(),
            null(),
            0,
        )
    } as isize
        <= 32
    {
        return Err("UAC abgebrochen oder Helfer fehlt".into());
    }
    Ok(())
}
