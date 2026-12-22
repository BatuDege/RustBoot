//! Test firmware. Nothing here opens host EFI variables or requests a real restart.
use super::*;
use std::{cell::RefCell, collections::HashMap, path::PathBuf};
#[derive(Default)]
struct State {
    vars: HashMap<String, Vec<u8>>,
    restarts: usize,
    fail_restart: bool,
}
thread_local! {static FW:RefCell<State>=RefCell::default();}
pub fn init() -> R<()> {
    Ok(())
}
pub fn read(n: &str) -> R<Option<Vec<u8>>> {
    Ok(FW.with_borrow(|f| f.vars.get(n).cloned()))
}
pub fn write(n: &str, b: &[u8]) -> R<()> {
    FW.with_borrow_mut(|f| {
        if b.is_empty() {
            f.vars.remove(n);
        } else {
            f.vars.insert(n.into(), b.to_vec());
        }
    });
    Ok(())
}
pub fn checked(n: &str, b: &[u8]) -> R<()> {
    write(n, b)
}
pub fn reboot() -> R<()> {
    FW.with_borrow_mut(|f| {
        if f.fail_restart {
            return Err("reboot failed".into());
        }
        f.restarts += 1;
        Ok(())
    })
}
fn root() -> PathBuf {
    std::env::temp_dir().join(format!(
        "rustboot-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ))
}
pub fn mount(_: &str) -> R<Esp> {
    Ok(Esp(root(), false))
}
pub fn sibling(name: &str) -> R<PathBuf> {
    Ok(root().join(name))
}
fn setup() -> Entry {
    let mut hd = [0; 42];
    hd[..4].copy_from_slice(&[4, 1, 42, 0]);
    hd[24..40].fill(7);
    hd[41] = 2;
    let mut rec = registration(&hd);
    let name = utf("RustBoot");
    rec.truncate(6 + name.len() + 42);
    rec.extend(file_node(r"\EFI\linux.efi"));
    let len = (rec.len() - 6 - name.len()) as u16;
    rec[4..6].copy_from_slice(&len.to_le_bytes());
    write("Boot0001", &rec).unwrap();
    write("BootOrder", &[1, 0]).unwrap();
    write("SecureBoot", &[0]).unwrap();
    parse(1, &rec).unwrap().0
}
#[test]
fn next_is_one_shot() {
    let e = setup();
    execute(Request::Boot(e.clone())).unwrap();
    assert_eq!(read("BootNext").unwrap(), Some(vec![1, 0]));
    assert!(execute(Request::Boot(e)).is_err());
    assert_eq!(order().unwrap(), [1]);
    assert_eq!(FW.with_borrow(|f| f.restarts), 1)
}
#[test]
fn failed_restart_restores_state() {
    let e = setup();
    FW.with_borrow_mut(|f| f.fail_restart = true);
    assert!(execute(Request::Boot(e)).is_err());
    assert!(read("BootNext").unwrap().is_none());
    write("OsIndicationsSupported", &1u64.to_le_bytes()).unwrap();
    write("OsIndications", &4u64.to_le_bytes()).unwrap();
    assert!(execute(Request::Firmware).is_err());
    assert_eq!(flag("OsIndications").unwrap(), 4)
}
#[test]
fn unsupported_setup_does_not_restart() {
    setup();
    assert!(execute(Request::Firmware).is_err());
    assert_eq!(FW.with_borrow(|f| f.restarts), 0)
}
#[test]
fn installation_round_trip() {
    let e = setup();
    let c = Config::new(vec![e]);
    fs::create_dir(root()).unwrap();
    fs::create_dir(root().join("EFI")).unwrap();
    let mut pe = vec![0; 256];
    pe[..2].copy_from_slice(b"MZ");
    pe[60] = 96;
    pe[96..102].copy_from_slice(b"PE\0\0\x64\x86");
    pe[188] = 10;
    fs::write(sibling(IMAGE).unwrap(), pe).unwrap();
    write("SecureBoot", &[1]).unwrap();
    assert!(execute(Request::Install(c.clone())).is_err());
    write("SecureBoot", &[0]).unwrap();
    let s = execute(Request::Install(c.clone())).unwrap();
    assert_eq!(s.config, Some(c.clone()));
    let id = s.installed.unwrap();
    write("BootOrder", &bytes(&[1])).unwrap();
    let scan = execute(Request::Scan).unwrap();
    assert!(scan.installed.is_none() && scan.message.contains("EFI/RustBoot"));
    assert_eq!(scan.config.as_ref(), Some(&c));
    for deleted in [false, true] {
        if deleted {
            write(&boot(id), &[]).unwrap();
        }
        let restored = execute(Request::RestoreEntry).unwrap();
        assert_eq!(restored.installed, Some(id));
        assert_eq!(restored.config.as_ref(), Some(&c));
        assert_eq!(restored.boot_order, [1, id]);
        assert!(!restored.active);
        write("BootOrder", &bytes(&[1])).unwrap();
    }
    let unknown = root().join("EFI/RustBoot/other.efi");
    fs::write(&unknown, b"other").unwrap();
    assert!(execute(Request::Install(c.clone())).is_err());
    assert_eq!(order().unwrap(), [1]);
    fs::remove_file(unknown).unwrap();
    assert_eq!(
        execute(Request::Install(c.clone())).unwrap().installed,
        Some(id)
    );
    let backup = root().join(format!("EFI/RustBoot-backup-{}", std::process::id()));
    assert_eq!(load(&backup.join("RustBoot").join(CONFIG)), Some(c));
    clean(&backup.join("RustBoot")).unwrap();
    fs::remove_dir(backup).unwrap();
    assert_eq!(order().unwrap(), [1, id]);
    assert!(execute(Request::Activate).is_err());
    execute(Request::Test).unwrap();
    assert_eq!(read("BootNext").unwrap().unwrap(), id.to_le_bytes());
    write("BootCurrent", &id.to_le_bytes()).unwrap();
    write("BootNext", &[]).unwrap();
    assert!(execute(Request::Activate).unwrap().active);
    let mut limine = registration(&hd(&s.entries[0]).unwrap());
    let offset = 6 + utf("RustBoot").len();
    limine.truncate(offset + 42);
    limine.extend(file_node(r"\EFI\limine\limine_x64.efi"));
    let size = (limine.len() - offset) as u16;
    limine[4..6].copy_from_slice(&size.to_le_bytes());
    write("Boot0004", &limine).unwrap();
    write("BootOrder", &bytes(&[id, 1, 4])).unwrap();
    let mut config = execute(Request::Scan).unwrap().config.unwrap();
    let mut entry = parse(4, &limine).unwrap().0;
    entry.hotkey = "L".into();
    config.entries.push(entry);
    execute(Request::Save(config)).unwrap();
    write("BootNext", &1u16.to_le_bytes()).unwrap();
    let scan = execute(Request::Scan).unwrap();
    assert!(scan.active);
    assert_eq!(scan.boot_next, Some(1));
    let saved = scan.config.unwrap();
    assert_eq!(
        saved.entries[saved.action("L").unwrap()]
            .resolve(&scan.entries)
            .unwrap()
            .boot_id,
        4
    );
    write("BootNext", &[]).unwrap();
    write("BootOrder", &bytes(&[1, id, 4])).unwrap();
    let scan = execute(Request::Scan).unwrap();
    assert!(!scan.active);
    assert_eq!(scan.current, Some(id));
    assert_eq!(scan.boot_order, [1, id, 4]);
    write("BootOrder", &bytes(&[id, 5, 1])).unwrap();
    assert!(execute(Request::Remove).unwrap().installed.is_none());
    assert_eq!(order().unwrap(), [5, 1]);
    fs::remove_file(sibling(IMAGE).unwrap()).unwrap();
    fs::remove_dir(root().join("EFI")).unwrap();
    fs::remove_dir(root()).unwrap()
}
