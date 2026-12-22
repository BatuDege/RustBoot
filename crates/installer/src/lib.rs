use common::*;
mod uki;
use platform::*;
#[cfg(test)]
mod fake;
#[cfg(test)]
use fake::{checked, init, mount, read, reboot, sibling, write};
use std::{fs, io::Write, path::Path};
const CONFIG: &str = "config.json";
const BACKUP: &str = "config.backup.json";
const IMAGE: &str = "bootloader.efi";
const ORDER: &str = "order.bin";
fn boot(id: u16) -> String {
    format!("Boot{id:04X}")
}
fn order() -> R<Vec<u16>> {
    let b = read("BootOrder")?.ok_or("BootOrder fehlt")?;
    if b.is_empty() || b.len() % 2 != 0 {
        return Err("BootOrder beschädigt".into());
    }
    Ok(ids(&b).collect())
}
fn bytes(list: &[u16]) -> Vec<u8> {
    list.iter().flat_map(|i| i.to_le_bytes()).collect()
}
fn change_order(old: &[u16], new: &[u16]) -> R<()> {
    if new.is_empty() || old != order()? {
        return Err("Startreihenfolge geändert oder leer".into());
    }
    checked("BootOrder", &bytes(new))
}
fn flag(name: &str) -> R<u64> {
    match read(name)? {
        None => Ok(0),
        Some(d) => Ok(u64::from_le_bytes(
            d.try_into().map_err(|_| "EFI-Flag ungültig")?,
        )),
    }
}
fn once(name: &str, value: &[u8]) -> R<()> {
    let old = read(name)?;
    if read("BootNext")?.is_some() || flag("OsIndications")? & 1 != 0 {
        return Err("Es ist bereits ein einmaliger Start geplant".into());
    }
    if let Err(e) = checked(name, value).and_then(|_| reboot()) {
        if read(name)?.as_deref() == Some(value) {
            write(name, old.as_deref().unwrap_or_default())?
        }
        return Err(e);
    }
    Ok(())
}
fn load(path: &Path) -> Option<Config> {
    if fs::metadata(path).ok()?.len() > MAX as u64 {
        return None;
    }
    Config::decode(&fs::read(path).ok()?)
}
fn store(dir: &Path, name: &str, data: &[u8]) -> R<()> {
    let temp = dir.join(format!("{name}.{}.new", std::process::id()));
    let path = dir.join(name);
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    if fs::read(&temp)? != data {
        return Err("Schreibprüfung fehlgeschlagen".into());
    }
    fs::rename(temp, &path)?;
    if fs::read(path)? != data {
        return Err("Datei beschädigt".into());
    }
    Ok(())
}
fn validate(c: &Config, live: &[Entry]) -> R<Vec<u8>> {
    let data = c.encode()?;
    if c.entries.iter().any(|e| e.resolve(live).is_none()) {
        return Err("Ziel fehlt oder ist mehrdeutig. Bitte aktualisieren.".into());
    }
    Ok(data)
}
fn save(dir: &Path, c: &Config, live: &[Entry]) -> R<()> {
    let b = validate(c, live)?;
    if let Some(prev) = load(&dir.join(CONFIG)) {
        store(dir, BACKUP, &prev.encode()?)?
    } else if load(&dir.join(BACKUP)).is_none() {
        store(dir, BACKUP, &b)?
    }
    store(dir, CONFIG, &b)
}
fn image() -> R<Vec<u8>> {
    let b = fs::read(sibling(IMAGE)?)?;
    if !b.starts_with(b"MZ") || b.len() < 256 {
        return Err("EFI-Datei ungültig".into());
    }
    let p = u32::from_le_bytes(b[60..64].try_into()?) as usize;
    if b.get(p..p + 6) != Some(b"PE\0\0\x64\x86") || b.get(p + 92..p + 94) != Some(&[10, 0]) {
        return Err("Keine x64 EFI-Anwendung".into());
    }
    Ok(b)
}
fn hd(entry: &Entry) -> R<Vec<u8>> {
    let b = read(&boot(entry.boot_id))?.ok_or("Bootziel fehlt")?;
    let start = 8 + 2 * ids(b.get(6..).ok_or("Ungültiges Bootziel")?)
        .position(|i| i == 0)
        .ok_or("Beschreibung fehlt")?;
    let mut nodes = &b[start..];
    while nodes.len() >= 4 {
        let n = ids(&nodes[2..]).next().unwrap() as usize;
        if n < 4 || n > nodes.len() {
            break;
        }
        if n == 42 && nodes[..4] == [4, 1, 42, 0] && nodes[24..40] == entry.guid {
            return Ok(nodes[..42].to_vec());
        }
        nodes = &nodes[n..]
    }
    Err("GPT-Gerätepfad fehlt".into())
}
fn clean(dir: &Path) -> R<()> {
    for name in [IMAGE, CONFIG, BACKUP, ORDER] {
        let file = dir.join(name);
        if file.try_exists()? {
            fs::remove_file(file)?
        }
    }
    fs::remove_dir(dir)?;
    Ok(())
}
fn prepare_dir(dir: &Path) -> R<()> {
    if dir.try_exists()? {
        let mut empty = true;
        for item in fs::read_dir(dir)? {
            let item = item?;
            if !item.file_type()?.is_file()
                || !matches!(
                    item.file_name().to_str(),
                    Some(IMAGE | CONFIG | BACKUP | ORDER)
                )
            {
                return Err(
                    "EFI/RustBoot enthält unbekannte Dateien. Installation abgebrochen.".into(),
                );
            }
            empty = false;
        }
        if !empty {
            let len = fs::metadata(dir.join(ORDER)).map(|m| m.len()).unwrap_or(0);
            if len == 0 || !len.is_multiple_of(2) {
                return Err(
                    "EFI/RustBoot vorhanden, Installationsnachweis fehlt oder ist ungültig.".into(),
                );
            }
            // Reserve a unique backup directory without replacing earlier backups.
            let backup = dir.with_file_name(format!("RustBoot-backup-{}", std::process::id()));
            fs::create_dir(&backup)
                .map_err(|e| format!("Sicherungsordner {}: {e}", backup.display()))?;
            fs::rename(dir, backup.join("RustBoot"))
                .map_err(|e| format!("Sicherung von EFI/RustBoot: {e}"))?;
        } else {
            return Ok(());
        }
    }
    fs::create_dir(dir).map_err(|e| format!("EFI/RustBoot anlegen: {e}"))?;
    Ok(())
}
fn install(dir: &Path, source: &Entry, c: &Config, live: &[Entry], old: &[u16]) -> R<()> {
    validate(c, live)?;
    let bin = image()?;
    let record = registration(&hd(source)?);
    prepare_dir(dir)?;
    let result = (|| -> R<()> {
        store(dir, ORDER, &bytes(old))?;
        store(dir, IMAGE, &bin)?;
        save(dir, c, live)?;
        register(record, old)
    })();
    if result.is_err() && order()? == old {
        clean(dir)?
    }
    result
}
fn recoverable(dir: &Path) -> Option<Config> {
    let len = fs::metadata(dir.join(ORDER)).ok()?.len();
    if len == 0 || !len.is_multiple_of(2) || !dir.join(IMAGE).is_file() {
        return None;
    }
    load(&dir.join(CONFIG))
}
fn register(record: Vec<u8>, old: &[u16]) -> R<()> {
    let mut id = 0x1000u16;
    let reuse = loop {
        if !old.contains(&id) {
            match read(&boot(id))? {
                None => break false,
                Some(data) if data == record => break true,
                _ => {}
            }
        }
        id = id.checked_add(1).ok_or("Kein freier Eintrag")?
    };
    let result = (|| -> R<()> {
        if !reuse {
            checked(&boot(id), &record).map_err(|e| format!("{} anlegen: {e}", boot(id)))?;
        }
        let mut new = old.to_vec();
        new.push(id);
        change_order(old, &new).map_err(|e| format!("BootOrder aktualisieren: {e}").into())
    })();
    if result.is_err() && order()? == old && !reuse && read(&boot(id))?.as_deref() == Some(&record)
    {
        write(&boot(id), &[])?
    }
    result
}
pub fn execute(req: Request) -> R<Snapshot> {
    init()?;
    let old = order()?;
    let mut entries = Vec::new();
    let mut own = None;
    for &id in &old {
        if let Some(data) = read(&boot(id))?
            && let Some((e, _)) = parse(id, &data)
        {
            if e.own() {
                if own.replace(e).is_some() {
                    return Err("Mehrere RustBoot-Einträge".into());
                }
            } else {
                entries.push(e)
            }
        }
    }
    let firmware_count = entries.len();
    if matches!(
        req,
        Request::Scan
            | Request::Install(_)
            | Request::Activate
            | Request::RestoreEntry
            | Request::Save(_)
    ) {
        let mut partitions: Vec<_> = entries
            .iter()
            .map(|e| e.guid)
            .chain(own.iter().map(|e| e.guid))
            .collect();
        #[cfg(not(test))]
        partitions.extend(platform::esp_guids());
        partitions.sort_unstable();
        partitions.dedup();
        for id in partitions {
            if let Ok(volume) = mount(&guid(id)) {
                uki::scan(&volume.0, id, &mut entries);
            }
        }
        entries[firmware_count..].sort_by(|a, b| a.path.cmp(&b.path));
    }
    let firmware = &entries[..firmware_count];
    let source = own
        .as_ref()
        .or_else(|| {
            firmware
                .iter()
                .find(|e| e.path.to_lowercase().ends_with("bootmgfw.efi"))
        })
        .or(firmware.first())
        .ok_or("Keine GPT-EFI-Ziele in BootOrder")?;
    let esp = guid(source.guid);
    let installed = own.as_ref().map(|e| e.boot_id);
    let current = read("BootCurrent")?.and_then(|b| ids(&b).next());
    let secure = read("SecureBoot")?.and_then(|b| b.first().map(|v| *v != 0));
    let setup = flag("OsIndicationsSupported")? & 1 != 0;
    let mut config = None;
    let mut message = String::new();
    if matches!(
        req,
        Request::Install(_)
            | Request::RestoreEntry
            | Request::Repair
            | Request::Activate
            | Request::Test
    ) && secure != Some(false)
    {
        return Err("Prototyp erfordert nachweislich deaktiviertes Secure Boot".into());
    }
    match req {
        Request::Boot(ref e) => once(
            "BootNext",
            &e.resolve(&entries)
                .ok_or("Ziel nicht gefunden")?
                .boot_id
                .to_le_bytes(),
        )?,
        Request::Firmware => {
            if !setup {
                return Err("Setup nicht unterstützt".into());
            }
            once("OsIndications", &(flag("OsIndications")? | 1).to_le_bytes())?
        }
        Request::Test => once(
            "BootNext",
            &installed.ok_or("Nicht installiert")?.to_le_bytes(),
        )?,
        Request::Activate => {
            let id = installed.ok_or("Nicht installiert")?;
            if current != Some(id) {
                return Err("Zuerst erfolgreich über RustBoot starten".into());
            }
            let volume = mount(&esp)?;
            let dir = volume.0.join("EFI").join("RustBoot");
            let saved = load(&dir.join(CONFIG)).ok_or("Konfiguration prüfen")?;
            validate(&saved, &entries)?;
            if !dir.join(IMAGE).is_file() {
                return Err("EFI-Datei fehlt".into());
            }
            let mut new = old.clone();
            new.retain(|v| *v != id);
            new.insert(0, id);
            change_order(&old, &new)?
        }
        _ => {
            let volume = match mount(&esp) {
                Ok(v) => Some(v),
                Err(e) if matches!(req, Request::Scan) => {
                    message = e.to_string();
                    None
                }
                Err(e) => return Err(e),
            };
            if let Some(volume) = volume {
                let dir = volume.0.join("EFI").join("RustBoot");
                match req {
                    Request::Scan => {
                        if installed.is_some() {
                            config = load(&dir.join(CONFIG));
                            if config.is_none() {
                                config = load(&dir.join(BACKUP));
                                message = "Hauptkonfiguration fehlt oder ist beschädigt".into()
                            }
                            if !dir.join(IMAGE).is_file() {
                                message = "EFI-Datei fehlt".into()
                            }
                        } else if dir.try_exists()? {
                            config = recoverable(&dir);
                            message =
                                "EFI/RustBoot vorhanden, aber kein Eintrag in BootOrder.".into();
                        }
                    }
                    Request::RestoreEntry if installed.is_none() => {
                        let saved = recoverable(&dir).ok_or("RustBoot-Dateien unvollständig")?;
                        validate(&saved, &entries)?;
                        register(registration(&hd(source)?), &old)?;
                    }
                    Request::Install(ref c) if installed.is_none() => {
                        install(&dir, source, c, &entries, &old)?
                    }
                    Request::Save(ref c) if installed.is_some() => save(&dir, c, &entries)?,
                    Request::Repair if installed.is_some() => {
                        fs::create_dir_all(&dir)?;
                        store(&dir, IMAGE, &image()?)?
                    }
                    Request::Remove => {
                        let id = installed.ok_or("Nicht installiert")?;
                        if !dir.join(ORDER).is_file() {
                            return Err("Installationsnachweis fehlt".into());
                        }
                        if read("BootNext")?.as_deref() == Some(&id.to_le_bytes()) {
                            return Err("Teststart steht aus".into());
                        }
                        let new: Vec<_> = old.iter().copied().filter(|v| *v != id).collect();
                        change_order(&old, &new)?;
                        if let Err(e) = write(&boot(id), &[]) {
                            change_order(&new, &old)?;
                            return Err(e);
                        }
                        clean(&dir)?
                    }
                    _ => return Err("Installationszustand geändert".into()),
                }
            }
        }
    }
    if matches!(
        req,
        Request::Install(_)
            | Request::RestoreEntry
            | Request::Save(_)
            | Request::Activate
            | Request::Remove
            | Request::Repair
    ) {
        let mut scan = execute(Request::Scan)?;
        if matches!(req, Request::RestoreEntry) && scan.installed.is_none() {
            return Err("UEFI-Eintrag nach Wiederherstellung nicht gefunden".into());
        }
        if let Request::Save(expected) | Request::Install(expected) = &req {
            if scan.config.as_ref() != Some(expected) || !scan.message.is_empty() {
                return Err(format!(
                    "Einstellungen nach dem Schreiben nicht bestätigt. Neu einlesen. {}",
                    scan.message
                )
                .into());
            }
            scan.message =
                "Einstellungen gespeichert und von der EFI-Partition zurückgelesen.".into();
        }
        if matches!(req, Request::Activate) && !scan.active {
            return Err("BootOrder nach Aktivierung verändert. Bitte neu einlesen.".into());
        }
        return Ok(scan);
    }
    Ok(Snapshot {
        entries,
        config,
        current,
        installed,
        active: installed.is_some() && installed == old.first().copied(),
        boot_order: old,
        boot_next: read("BootNext")?.and_then(|b| ids(&b).next()),
        secure,
        setup,
        esp,
        message,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_survives_corruption() {
        let dir = std::env::temp_dir().join(format!("rustboot-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut c = Config::new(vec![Entry {
            uki: false,
            boot_id: 7,
            name: "Linux".into(),
            path: r"\linux.efi".into(),
            guid: [1; 16],
            hotkey: String::new(),
        }]);
        save(&dir, &c, &c.entries).unwrap();
        c.timeout_ms = 500;
        save(&dir, &c, &c.entries).unwrap();
        fs::write(dir.join(CONFIG), b"bad").unwrap();
        assert!(load(&dir.join(CONFIG)).is_none());
        assert_eq!(load(&dir.join(BACKUP)).unwrap().timeout_ms, 2000);
        clean(&dir).unwrap()
    }
}
