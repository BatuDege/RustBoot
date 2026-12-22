#![no_std]
#![no_main]
extern crate alloc;
mod usb;
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use common::*;
use uefi::{
    CString16,
    fs::FileSystem,
    prelude::*,
    println,
    proto::{
        ProtocolPointer, console::text::Key, device_path::DevicePath, loaded_image::LoadedImage,
        media::fs::SimpleFileSystem, unsafe_protocol,
    },
    runtime::{ResetType, VariableAttributes, VariableVendor},
    system,
};
const V: &VariableVendor = &VariableVendor::GLOBAL_VARIABLE;
fn var(name: &str) -> Option<Vec<u8>> {
    Some(
        runtime::get_variable_boxed(&CString16::try_from(name).ok()?, V)
            .ok()?
            .0
            .into_vec(),
    )
}
fn number(name: &str) -> u64 {
    var(name)
        .and_then(|b| b.try_into().ok())
        .map(u64::from_le_bytes)
        .unwrap_or_default()
}
fn protocol<P: ProtocolPointer + ?Sized>(handle: Handle) -> Option<boot::ScopedProtocol<P>> {
    // Firmware owns these interfaces. Use them only during boot services on this thread.
    unsafe {
        boot::open_protocol(
            boot::OpenProtocolParams {
                handle,
                agent: boot::image_handle(),
                controller: None,
            },
            boot::OpenProtocolAttributes::GetProtocol,
        )
        .ok()
    }
}
// Prefix of EFI_SIMPLE_TEXT_INPUT_EX_PROTOCOL. EFI_KEY_DATA occupies 12 bytes, aligned to 4.
#[repr(C)]
#[unsafe_protocol("dd9e7534-7762-4698-8c14-f58517a625aa")]
struct InputEx {
    reset: usize,
    read: unsafe extern "efiapi" fn(*mut InputEx, *mut [u32; 3]) -> Status,
}
fn keyboard() -> Option<boot::ScopedProtocol<InputEx>> {
    let table = uefi::table::system_table_raw()?;
    // Console handle is supplied by the active system table.
    protocol(unsafe { Handle::from_ptr(table.as_ref().stdin_handle) }?)
}
fn key(ex: &mut Option<boot::ScopedProtocol<InputEx>>) -> String {
    if let Some(input) = ex {
        let mut data = [0u32; 3];
        // Input and output buffer live for the complete synchronous call.
        let status = unsafe { (input.read)(&mut **input, &mut data) };
        if status == Status::SUCCESS {
            return translate(data[0] as u16, (data[0] >> 16) as u16);
        }
        if status == Status::NOT_READY {
            return String::new();
        }
        *ex = None;
    }
    match system::with_stdin(|s| s.read_key().ok().flatten()) {
        Some(Key::Printable(c)) => translate(0, u16::from(c)),
        Some(Key::Special(s)) => translate(s.0, 0),
        None => String::new(),
    }
}
fn translate(scan: u16, ch: u16) -> String {
    match scan {
        1 => "UP".into(),
        2 => "DOWN".into(),
        23 => "ESC".into(),
        11..=22 => format!("F{}", scan - 10),
        0 if ch == 13 => "ENTER".into(),
        0 if ch == 32 => "SPACE".into(),
        0 if (32..127).contains(&ch) => (ch as u8 as char).to_ascii_uppercase().to_string(),
        _ => String::new(),
    }
}
type LaunchResult<T> = core::result::Result<T, String>;

fn load_uki_buffer(h: Handle, name: &str, path: &DevicePath) -> LaunchResult<Handle> {
    use uefi::proto::media::file::{File, FileAttribute, FileInfo, FileMode};
    let name = CString16::try_from(name).map_err(|_| "UKI: ungueltiger Dateiname")?;
    let mut buffer = Vec::new();
    {
        let mut fs = protocol::<SimpleFileSystem>(h).ok_or("UKI: Dateisystem fehlt")?;
        let mut root = fs
            .open_volume()
            .map_err(|e| format!("OpenVolume: {:?}", e.status()))?;
        let mut file = root
            .open(&name, FileMode::Read, FileAttribute::empty())
            .map_err(|e| format!("Open: {:?}", e.status()))?
            .into_regular_file()
            .ok_or("UKI: keine Datei")?;
        let size = file
            .get_boxed_info::<FileInfo>()
            .map_err(|e| format!("GetInfo: {:?}", e.status()))?
            .file_size() as usize;
        if !(1..=512 * 1024 * 1024).contains(&size) {
            return Err(format!("UKI: Puffergroesse unzulaessig ({size} Bytes)"));
        }
        buffer
            .try_reserve_exact(size)
            .map_err(|_| format!("UKI: kein Speicher fuer {size} Bytes"))?;
        buffer.resize(size, 0);
        let read = file
            .read(&mut buffer)
            .map_err(|e| format!("Read: {:?}", e.status()))?;
        if read != size {
            return Err(format!("UKI: nur {read}/{size} Bytes gelesen"));
        }
    }
    boot::load_image(
        boot::image_handle(),
        boot::LoadImageSource::FromBuffer {
            buffer: &buffer,
            file_path: Some(path),
        },
    )
    .map_err(|e| format!("LoadImage RAM: {:?}", e.status()))
}

fn launch(target: &Entry, live: &[Entry]) -> LaunchResult<()> {
    let raw;
    let (current, options) = if target.uki {
        uki_name(&target.path).ok_or("UKI: ungueltiger Pfad")?;
        (target, &[][..])
    } else {
        let current = target
            .resolve(live)
            .ok_or("UEFI-Ziel fehlt oder ist mehrdeutig")?;
        raw = var(&format!("Boot{:04X}", current.boot_id)).ok_or("Bootvariable fehlt")?;
        (
            current,
            parse(current.boot_id, &raw)
                .ok_or("Ungueltige Bootvariable")?
                .1,
        )
    };
    for h in boot::find_handles::<SimpleFileSystem>()
        .map_err(|e| format!("Dateisysteme: {:?}", e.status()))?
    {
        let Some(dp) = protocol::<DevicePath>(h) else {
            continue;
        };
        if !dp.node_iter().any(|n| {
            let b = n.data();
            b.len() == 38
                && n.device_type().0 == 4
                && n.sub_type().0 == 1
                && b[20..36] == current.guid
        }) {
            continue;
        }
        let mut bytes = dp.as_bytes().to_vec();
        bytes.truncate(bytes.len().checked_sub(4).ok_or("Geraetepfad zu kurz")?);
        bytes.extend(file_node(&current.path));
        drop(dp);
        let path =
            <&DevicePath>::try_from(bytes.as_slice()).map_err(|_| "Geraetepfad ungueltig")?;
        let child = match boot::load_image(
            boot::image_handle(),
            boot::LoadImageSource::FromDevicePath {
                device_path: path,
                boot_policy: uefi::proto::BootPolicy::ExactMatch,
            },
        ) {
            Ok(child) => child,
            Err(e)
                if target.uki
                    && matches!(
                        e.status(),
                        Status::NOT_FOUND
                            | Status::DEVICE_ERROR
                            | Status::LOAD_ERROR
                            | Status::UNSUPPORTED
                            | Status::BAD_BUFFER_SIZE
                    ) =>
            {
                load_uki_buffer(h, &current.path, path)
                    .map_err(|second| format!("LoadImage: {:?}; {second}", e.status()))?
            }
            Err(e) => return Err(format!("LoadImage: {:?}", e.status())),
        };
        if !options.is_empty() {
            let mut image = protocol::<LoadedImage>(child).ok_or("LoadedImage fehlt")?;
            // Preserve the original Boot#### optional data until StartImage returns.
            unsafe { image.set_load_options(options.as_ptr(), options.len() as u32) }
        }
        return boot::start_image(child).map_err(|e| format!("StartImage: {:?}", e.status()));
    }
    Err("Keine lesbare EFI-Partition mit passender GPT-ID".into())
}
fn reset(kind: ResetType) -> ! {
    runtime::reset(kind, Status::SUCCESS, None)
}
fn config() -> Option<Config> {
    let mut fs = FileSystem::new(boot::get_image_file_system(boot::image_handle()).ok()?);
    for name in [
        cstr16!("\\EFI\\RustBoot\\config.json"),
        cstr16!("\\EFI\\RustBoot\\config.backup.json"),
    ] {
        if fs.metadata(name).is_ok_and(|f| f.file_size() <= MAX as u64)
            && let Ok(b) = fs.read(name)
            && let Some(c) = Config::decode(&b)
        {
            return Some(c);
        }
    }
    None
}
#[entry]
fn main() -> Status {
    if uefi::helpers::init().is_err() {
        return Status::ABORTED;
    }
    let mut input = keyboard();
    let _ = boot::set_watchdog_timer(0, 0x10000, None);
    let live: Vec<_> = ids(&var("BootOrder").unwrap_or_default())
        .filter_map(|id| Some(parse(id, &var(&format!("Boot{id:04X}"))?)?.0))
        .filter(|e| !e.own())
        .collect();
    let saved = config();
    let recovery = saved.is_none();
    let mut c = saved.unwrap_or_else(|| Config::new(live.clone()));
    for e in &live {
        if !c.entries.iter().any(|x| x.same(e)) {
            c.entries.push(e.clone())
        }
    }
    let mut choice = None;
    if !recovery && !c.show_menu {
        choice = Some(c.default_entry);
        for tick in 0..c.timeout_ms.div_ceil(10) {
            let mut k = key(&mut input);
            if tick == 0 && k.is_empty() {
                k = usb::held(&c).unwrap_or_default();
            }
            if matches!(k.as_str(), "ESC" | "SPACE") {
                choice = None;
                break;
            }
            if let Some(i) = c.action(&k) {
                choice = Some(i);
                break;
            }
            boot::stall(10000);
        }
    }
    let n = c.entries.len();
    let count = n + 5;
    let mut pos = c.default_entry.min(n);
    let mut failed = None;
    let mut msg = if recovery {
        "Konfiguration fehlt oder ist ungueltig"
    } else {
        ""
    }
    .to_string();
    loop {
        if let Some(i) = choice.take() {
            match i.checked_sub(n) {
                None => {
                    let entry = &c.entries[i];
                    let detail = launch(entry, &live)
                        .err()
                        .unwrap_or_else(|| "StartImage: SUCCESS, Loader zurueckgekehrt".into());
                    msg = format!(
                        "{}  {}\n{detail}",
                        if entry.uki { "UKI" } else { "UEFI" },
                        entry.path
                    );
                    pos = i;
                    failed = Some(i);
                }
                Some(0) => {
                    if number("OsIndicationsSupported") & 1 != 0
                        && runtime::set_variable(
                            cstr16!("OsIndications"),
                            V,
                            VariableAttributes::from_bits_truncate(7),
                            &(number("OsIndications") | 1).to_le_bytes(),
                        )
                        .is_ok()
                    {
                        reset(ResetType::COLD)
                    }
                    msg = "Firmware-Setup nicht verfuegbar".into()
                }
                Some(1) => {
                    println!("Tastaturtest - ESC beendet");
                    loop {
                        let k = key(&mut input);
                        if k == "ESC" {
                            break;
                        }
                        if !k.is_empty() {
                            println!("{}", k)
                        }
                        boot::stall(10000)
                    }
                }
                Some(2) => reset(ResetType::COLD),
                Some(3) => reset(ResetType::SHUTDOWN),
                _ => return Status::ABORTED,
            }
        }
        let _ = system::with_stdout(|o| o.clear());
        println!("RustBoot    Pfeile / Enter\n{}\n", msg);
        let start = pos / 12 * 12;
        for i in start..count.min(start + 12) {
            let label = if i < n {
                format!("{} [{}]", c.entries[i].name, c.entries[i].hotkey)
            } else {
                [
                    "UEFI Setup",
                    "Tastaturtest",
                    "Neustart",
                    "Ausschalten",
                    "Zur Firmware",
                ][i - n]
                    .into()
            };
            println!("{} {}", if i == pos { ">" } else { " " }, label)
        }
        loop {
            boot::stall(10000);
            let k = key(&mut input);
            match k.as_str() {
                "UP" => pos = (pos + count - 1) % count,
                "DOWN" => pos = (pos + 1) % count,
                "ENTER" => choice = Some(pos),
                _ => {
                    choice = c.action(&k);
                    if choice.is_none() || choice == failed {
                        continue;
                    }
                }
            }
            break;
        }
    }
}
