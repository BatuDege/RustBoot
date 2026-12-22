use super::*;
use std::fs;
pub fn init() -> R<()> {
    if !std::path::Path::new("/sys/firmware/efi/efivars").is_dir() {
        return Err("efivarfs fehlt".into());
    }
    Ok(())
}
fn variable(name: &str) -> String {
    format!("/sys/firmware/efi/efivars/{name}-8be4df61-93ca-11d2-aa0d-00e098032b8c")
}
pub fn read(name: &str) -> R<Option<Vec<u8>>> {
    match fs::read(variable(name)) {
        Ok(data) => Ok(Some(
            data.get(4..).ok_or("EFI-Daten unvollständig")?.to_vec(),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn write(name: &str, data: &[u8]) -> R<()> {
    if data.is_empty() {
        fs::remove_file(variable(name))?
    } else {
        let mut b = 7u32.to_le_bytes().to_vec();
        b.extend(data);
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(variable(name))?;
        if f.write(&b)? != b.len() {
            return Err("Unvollständige EFI-Variable".into());
        }
    }
    Ok(())
}
pub fn mount(id: &str) -> R<Esp> {
    let dev = fs::canonicalize(format!("/dev/disk/by-partuuid/{id}"))?;
    let dev = dev.to_str().ok_or("Ungültiges Gerät")?;
    if command("/usr/bin/lsblk", &["-ndo", "PARTTYPE", dev])?.to_lowercase()
        != "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"
    {
        return Err("Keine EFI-Partition".into());
    }
    let path = PathBuf::from(format!("/run/rustboot-{}", std::process::id()));
    fs::create_dir(&path)?;
    if let Err(e) = command(
        "/usr/bin/mount",
        &[
            "-t",
            "vfat",
            "-o",
            "nosuid,nodev,noexec,umask=077",
            dev,
            path.to_str().unwrap(),
        ],
    ) {
        let _ = fs::remove_dir(&path);
        return Err(e);
    }
    Ok(Esp(path, true))
}
pub fn unmount(esp: &Esp) {
    if esp.1 {
        let _ = command("/usr/bin/umount", &[esp.0.to_str().unwrap()]);
        let _ = fs::remove_dir(&esp.0);
    }
}
pub fn reboot() -> R<()> {
    command("/usr/bin/systemctl", &["reboot"])?;
    Ok(())
}
pub fn elevate(port: u16, token: &str) -> R<()> {
    Command::new("/usr/bin/pkexec")
        .arg(sibling("helper")?)
        .arg(port.to_string())
        .arg(token)
        .spawn()?;
    Ok(())
}
