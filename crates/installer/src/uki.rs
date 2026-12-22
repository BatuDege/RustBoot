use super::*;
#[cfg(test)]
#[test]
fn omarchy_and_limine_are_independent() {
    let root = std::env::temp_dir().join(format!("rustboot-uki-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let linux = root.join("EFI/Linux");
    fs::create_dir_all(&linux).unwrap();
    let mut pe = [0u8; 512];
    pe[..2].copy_from_slice(b"MZ");
    pe[60] = 64;
    pe[64..71].copy_from_slice(b"PE\0\0\x64\x86\x01");
    pe[84] = 70;
    pe[88..90].copy_from_slice(&[11, 2]);
    pe[156] = 10;
    fs::write(linux.join("unrelated.efi"), pe).unwrap();
    pe[158..164].copy_from_slice(b".linux");
    pe[174] = 1;
    pe[179] = 1;
    fs::write(linux.join("omarchy_linux.EFI"), pe).unwrap();
    let limine = Entry {
        uki: false,
        boot_id: 4,
        guid: [7; 16],
        name: "Limine".into(),
        path: r"\EFI\limine\limine_x64.efi".into(),
        hotkey: String::new(),
    };
    let mut live = vec![limine];
    let mut cfg = Config::new(live.clone());
    scan(&root, [8; 16], &mut live);
    assert_eq!(live.len(), 2);
    cfg.suggest_ukis(&live);
    cfg.suggest_ukis(&live);
    let saved = Config::decode(&validate(&cfg, &live).unwrap()).unwrap();
    assert_eq!(saved.entries.len(), 2);
    assert_eq!(saved.action("O"), Some(1));
    assert_eq!(saved.action("L"), Some(0));
    assert!(saved.entries[1].uki);
    assert_eq!(saved.entries[1].guid, [8; 16]);
    assert_eq!(saved.entries[0].boot_id, 4);
    assert!(execute(Request::Boot(live[1].clone())).is_err());
    let mut other = live[1].clone();
    other.path = r"\EFI\Linux\omarchy-lts.efi".into();
    live.push(other);
    let mut ambiguous = Config::new(live.clone());
    ambiguous.suggest_ukis(&live);
    assert_eq!(ambiguous.action("O"), None);
    let mut occupied = Config::new(live[..1].to_vec());
    occupied.entries[0].hotkey = "O".into();
    occupied.suggest_ukis(&live[..2]);
    assert_eq!(occupied.action("O"), Some(0));
    assert_eq!(occupied.entries[1].hotkey, "");
    assert!(uki_name(r"\EFI\Linux\..\other.efi").is_none());
    fs::remove_dir_all(root).unwrap();
}
use std::io::{Read, Seek, SeekFrom};

// Inspect the PE section table only. A UKI can be hundreds of megabytes.
fn is_uki(path: &Path) -> std::io::Result<bool> {
    let mut f = fs::File::open(path)?;
    let mut dos = [0; 64];
    f.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Ok(false);
    }
    f.seek(SeekFrom::Start(
        u32::from_le_bytes(dos[60..].try_into().unwrap()) as u64,
    ))?;
    let mut header = [0; 24];
    f.read_exact(&mut header)?;
    let count = u16::from_le_bytes([header[6], header[7]]);
    let optional = u16::from_le_bytes([header[20], header[21]]);
    if &header[..6] != b"PE\0\0\x64\x86" || count > 96 || optional < 70 {
        return Ok(false);
    }
    let mut opt = [0; 70];
    f.read_exact(&mut opt)?;
    if opt[..2] != [11, 2] || opt[68..] != [10, 0] {
        return Ok(false);
    }
    f.seek(SeekFrom::Current(i64::from(optional) - 70))?;
    let len = f.metadata()?.len();
    for _ in 0..count {
        let mut section = [0; 40];
        f.read_exact(&mut section)?;
        if &section[..8] == b".linux\0\0" {
            let size = u32::from_le_bytes(section[16..20].try_into().unwrap()) as u64;
            let offset = u32::from_le_bytes(section[20..24].try_into().unwrap()) as u64;
            return Ok(size > 0 && offset > 0 && offset + size <= len);
        }
    }
    Ok(false)
}

pub(super) fn scan(root: &Path, guid: [u8; 16], entries: &mut Vec<Entry>) {
    let Ok(files) = fs::read_dir(root.join("EFI").join("Linux")) else {
        return;
    };
    for file in files.flatten() {
        let Ok(name) = file.file_name().into_string() else {
            continue;
        };
        let path = format!(r"\EFI\Linux\{name}");
        if uki_name(&path).is_none()
            || !file.file_type().is_ok_and(|t| t.is_file())
            || !is_uki(&file.path()).unwrap_or(false)
        {
            continue;
        }
        let label = if name.to_ascii_lowercase().starts_with("omarchy") {
            "Omarchy"
        } else {
            "Linux"
        };
        entries.push(Entry {
            uki: true,
            boot_id: 0,
            guid,
            path,
            name: format!("{label} UKI · {name}").chars().take(128).collect(),
            hotkey: String::new(),
        });
    }
}
