use common::*;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
    time::Duration,
};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
pub type R<T> = Result<T, Box<dyn std::error::Error>>;
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Request {
    Scan,
    Save(Config),
    Install(Config),
    Test,
    Activate,
    Remove,
    Boot(Entry),
    Firmware,
    Repair,
    RestoreEntry,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Snapshot {
    pub entries: Vec<Entry>,
    pub config: Option<Config>,
    pub current: Option<u16>,
    pub boot_order: Vec<u16>,
    pub boot_next: Option<u16>,
    pub installed: Option<u16>,
    pub active: bool,
    pub secure: Option<bool>,
    pub setup: bool,
    pub esp: String,
    pub message: String,
}
pub fn guid(mut g: [u8; 16]) -> String {
    g[..4].reverse();
    g[4..6].reverse();
    g[6..8].reverse();
    let s = format!("{:032x}", u128::from_be_bytes(g));
    format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    )
}
pub fn esp_guids() -> Vec<[u8; 16]> {
    #[cfg(windows)]
    let output = command(
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"Get-Partition | Where-Object { $_.GptType -eq '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}' } | ForEach-Object { ([guid]$_.Guid).ToString() }"#,
        ],
    );
    #[cfg(target_os = "linux")]
    let output = command("/usr/bin/lsblk", &["-rn", "-o", "PARTUUID,PARTTYPE"]);
    output
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let s = fields.next()?;
            #[cfg(target_os = "linux")]
            if !fields
                .next()?
                .eq_ignore_ascii_case("c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
            {
                return None;
            }
            let mut bytes = u128::from_str_radix(&s.replace('-', ""), 16)
                .ok()?
                .to_be_bytes();
            bytes[..4].reverse();
            bytes[4..6].reverse();
            bytes[6..8].reverse();
            guid(bytes).eq_ignore_ascii_case(s).then_some(bytes)
        })
        .collect()
}
pub fn command(exe: &str, args: &[&str]) -> R<String> {
    let o = Command::new(exe).args(args).output()?;
    if !o.status.success() {
        return Err(format!("{exe} {} {}", o.status, String::from_utf8_lossy(&o.stderr)).into());
    }
    Ok(String::from_utf8(o.stdout)?.trim().to_owned())
}
pub fn checked(name: &str, data: &[u8]) -> R<()> {
    write(name, data)?;
    if read(name)?.as_deref() != Some(data) {
        return Err(format!("Firmwareprüfung fehlgeschlagen: {name}").into());
    }
    Ok(())
}
pub struct Esp(pub PathBuf, pub bool);
impl Drop for Esp {
    fn drop(&mut self) {
        unmount(self)
    }
}
pub fn sibling(name: &str) -> R<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(name))
}
fn channel(s: TcpStream) -> R<TcpStream> {
    // On Windows accepted sockets inherit the listener's nonblocking mode.
    s.set_nonblocking(false)?;
    let timeout = Some(Duration::from_secs(30));
    s.set_read_timeout(timeout)?;
    s.set_write_timeout(timeout)?;
    Ok(s)
}
pub fn submit(request: Request) -> R<Snapshot> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Zufallsquelle fehlt")?;
    let token = format!("{:032x}", u128::from_le_bytes(bytes));
    let port = server.local_addr()?.port();
    elevate(port, &token)?;
    server.set_nonblocking(true)?;
    let start = std::time::Instant::now();
    loop {
        if start.elapsed() > Duration::from_secs(90) {
            return Err("Keine Antwort vom Helfer".into());
        }
        match server.accept() {
            Ok((s, _)) => {
                let mut s = channel(s)?;
                let mut proof = [0; 32];
                s.read_exact(&mut proof)?;
                if proof != token.as_bytes() {
                    continue;
                }
                serde_json::to_writer(&mut s, &request)?;
                s.shutdown(std::net::Shutdown::Write)?;
                let response: Result<Snapshot, String> =
                    serde_json::from_reader(s.take(1024 * 1024))?;
                return Ok(response?);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(e.into()),
        }
    }
}
pub fn serve(run: fn(Request) -> R<Snapshot>) -> R<()> {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().ok_or("Port fehlt")?.parse()?;
    let token = args.next().ok_or("Token fehlt")?;
    if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Token ungültig".into());
    }
    let mut s = channel(TcpStream::connect(("127.0.0.1", port))?)?;
    s.write_all(token.as_bytes())?;
    let request: Request = serde_json::from_reader((&mut s).take(512 * 1024))?;
    let result = run(request).map_err(|e| e.to_string());
    serde_json::to_writer(s, &result)?;
    Ok(())
}

#[test]
fn channel_waits_for_delayed_helper_data() -> R<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let mut helper = TcpStream::connect(listener.local_addr()?)?;
    let (stream, _) = listener.accept()?;
    stream.set_nonblocking(true)?;
    let mut app = channel(stream)?;
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        helper.write_all(b"ok")
    });
    let mut reply = [0; 2];
    app.read_exact(&mut reply)?;
    writer.join().unwrap()?;
    assert_eq!(&reply, b"ok");
    Ok(())
}
