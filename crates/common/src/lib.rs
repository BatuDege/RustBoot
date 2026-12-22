#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
use serde::{Deserialize, Serialize};
pub const OWN: &str = r"\EFI\RustBoot\bootloader.efi";
pub const MAX: usize = 65536;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    #[serde(default, skip_serializing_if = "is_false")]
    pub uki: bool,
    pub boot_id: u16,
    pub guid: [u8; 16],
    pub path: String,
    pub name: String,
    pub hotkey: String,
}
fn is_false(value: &bool) -> bool {
    !value
}
pub fn uki_name(path: &str) -> Option<&str> {
    let prefix = r"\EFI\Linux\";
    let file = path.get(prefix.len()..)?;
    (path.get(..prefix.len())?.eq_ignore_ascii_case(prefix)
        && file.len() > 4
        && file.len() <= 255
        && !file.contains(['/', '\\', ':'])
        && !file.chars().any(char::is_control)
        && file.to_ascii_lowercase().ends_with(".efi"))
    .then_some(file)
}
impl Entry {
    pub fn same(&self, b: &Self) -> bool {
        self.uki == b.uki && self.guid == b.guid && self.path.eq_ignore_ascii_case(&b.path)
    }
    pub fn own(&self) -> bool {
        self.path.eq_ignore_ascii_case(OWN)
    }
    pub fn resolve<'a>(&self, list: &'a [Self]) -> Option<&'a Self> {
        let mut matches = list.iter().filter(|e| self.same(e));
        matches
            .clone()
            .find(|e| e.boot_id == self.boot_id)
            .or_else(|| {
                let e = matches.next()?;
                matches.next().is_none().then_some(e)
            })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Config {
    pub version: u8,
    pub timeout_ms: u32,
    pub show_menu: bool,
    pub default_entry: usize,
    pub firmware_setup: String,
    pub entries: Vec<Entry>,
}
pub fn valid_key(s: &str) -> bool {
    s.is_empty()
        || (s.len() == 1
            && (s.as_bytes()[0].is_ascii_uppercase() || s.as_bytes()[0].is_ascii_digit()))
        || (1..=12).any(|i| s == format!("F{i}"))
}
impl Config {
    pub fn suggest_ukis(&mut self, live: &[Entry]) {
        for e in live.iter().filter(|e| e.uki) {
            if self.entries.len() < 128 && !self.entries.iter().any(|x| x.same(e)) {
                self.entries.push(e.clone());
            }
        }
        for key in ["O", "L"] {
            if self.action(key).is_some() {
                continue;
            }
            let mut candidates = self.entries.iter().enumerate().filter(|(_, e)| {
                let path = e.path.to_ascii_lowercase();
                if key == "O" {
                    e.uki
                        && path.starts_with(r"\efi\linux\omarchy")
                        && !path.contains("fallback")
                        && !path.contains("rescue")
                } else {
                    !e.uki && (e.name.eq_ignore_ascii_case("limine") || path.contains(r"\limine\"))
                }
            });
            if let Some((i, e)) = candidates.next()
                && candidates.next().is_none()
                && e.hotkey.is_empty()
            {
                self.entries[i].hotkey = key.into();
            }
        }
    }
    pub fn new(mut entries: Vec<Entry>) -> Self {
        entries.retain(|e| !e.own());
        let mut win = false;
        let mut linux = false;
        for e in &mut entries {
            if e.path.to_ascii_lowercase().contains("bootmgfw.efi") {
                if !win {
                    e.hotkey = "W".into();
                    win = true
                }
            } else if !linux
                && !e.uki
                && !e.name.eq_ignore_ascii_case("limine")
                && !e.path.to_ascii_lowercase().contains(r"\limine\")
            {
                e.hotkey = "X".into();
                linux = true
            }
        }
        Self {
            version: 1,
            timeout_ms: 2000,
            show_menu: false,
            default_entry: 0,
            firmware_setup: "Y".into(),
            entries,
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1
            || !(250..=10000).contains(&self.timeout_ms)
            || self.default_entry >= self.entries.len()
            || self.entries.len() > 128
        {
            return Err("Version, Zeitfenster oder Standardziel ungültig");
        }
        if !valid_key(&self.firmware_setup) {
            return Err("Ungültige Setup-Taste");
        }
        for (i, e) in self.entries.iter().enumerate() {
            if e.own()
                || (e.uki && uki_name(&e.path).is_none())
                || e.name.trim().is_empty()
                || e.name.len() > 128
                || e.name.chars().any(char::is_control)
                || !e.path.starts_with('\\')
                || !e.path.to_ascii_lowercase().ends_with(".efi")
            {
                return Err("Ungültiger Eintrag");
            }
            if !valid_key(&e.hotkey)
                || (!e.hotkey.is_empty()
                    && (self.firmware_setup == e.hotkey
                        || self.entries[..i].iter().any(|b| b.hotkey == e.hotkey)))
            {
                return Err("Ungültige oder doppelte Taste");
            }
        }
        Ok(())
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX {
            return None;
        }
        let c: Self = serde_json::from_slice(bytes).ok()?;
        c.validate().ok()?;
        Some(c)
    }
    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        self.validate()?;
        let b = serde_json::to_vec_pretty(self).map_err(|_| "JSON")?;
        if b.len() > MAX {
            return Err("Konfiguration zu groß");
        }
        Ok(b)
    }
    pub fn action(&self, key: &str) -> Option<usize> {
        if key.is_empty() {
            None
        } else if key == self.firmware_setup {
            Some(self.entries.len())
        } else {
            self.entries.iter().position(|e| e.hotkey == key)
        }
    }
}
pub fn ids(data: &[u8]) -> impl Iterator<Item = u16> + '_ {
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
}
fn wide(data: &[u8]) -> Option<(String, usize)> {
    let n = ids(data).position(|v| v == 0)?;
    Some((
        String::from_utf16_lossy(&ids(data).take(n).collect::<Vec<_>>()),
        2 * n + 2,
    ))
}
pub fn parse(boot_id: u16, data: &[u8]) -> Option<(Entry, &[u8])> {
    if data.first()? & 1 == 0 {
        return None;
    }
    let len = ids(data.get(4..)?).next()? as usize;
    let (name, n) = wide(data.get(6..)?)?;
    let (mut nodes, opts) = data.get(6 + n..)?.split_at_checked(len)?;
    let mut guid = None;
    let mut file = None;
    loop {
        let size = ids(nodes.get(2..)?).next()? as usize;
        if size < 4 {
            return None;
        }
        let (node, rest) = nodes.split_at_checked(size)?;
        nodes = rest;
        match (node[0], node[1]) {
            (4, 1) if size == 42 && node[41] == 2 => guid = Some(node[24..40].try_into().ok()?),
            (4, 4) if file.is_none() => file = Some(wide(&node[4..])?.0),
            (127, 255) if rest.is_empty() => break,
            (127, _) | (4, _) => return None,
            _ => {}
        }
    }
    let path = file?.replace('/', "\\");
    if !path.starts_with('\\')
        || !path.to_ascii_lowercase().ends_with(".efi")
        || path.split('\\').any(|p| p == ".." || p == ".")
    {
        return None;
    }
    Some((
        Entry {
            uki: false,
            boot_id,
            guid: guid?,
            path,
            name,
            hotkey: String::new(),
        },
        opts,
    ))
}
pub fn utf(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
pub fn file_node(path: &str) -> Vec<u8> {
    let b = utf(path);
    let mut out = alloc::vec![4, 4];
    out.extend(((4 + b.len()) as u16).to_le_bytes());
    out.extend(b);
    out.extend([127, 255, 4, 0]);
    out
}
pub fn registration(hd: &[u8]) -> Vec<u8> {
    let f = file_node(OWN);
    let mut v = alloc::vec![1, 0, 0, 0];
    v.extend(((hd.len() + f.len()) as u16).to_le_bytes());
    v.extend(utf("RustBoot"));
    v.extend(hd);
    v.extend(f);
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Vec<u8> {
        let mut hd = [0; 42];
        hd[..4].copy_from_slice(&[4, 1, 42, 0]);
        hd[41] = 2;
        registration(&hd)
    }
    #[test]
    fn truncated() {
        let v = sample();
        for n in 0..v.len() {
            assert!(parse(0, &v[..n]).is_none())
        }
        assert!(parse(0, &v).unwrap().0.own())
    }
    #[test]
    fn keys() {
        let mut e = parse(1, &sample()).unwrap().0;
        e.path = r"\linux.efi".into();
        let mut c = Config::new(alloc::vec![e.clone()]);
        assert_eq!(c.action("X"), Some(0));
        assert_eq!(Config::decode(&c.encode().unwrap()), Some(c.clone()));
        c.entries[0].hotkey = "Y".into();
        assert!(c.validate().is_err());
        assert!(!valid_key("ESC"));
        assert!(valid_key("F12"));
        e.boot_id = 2;
        assert_eq!(c.entries[0].resolve(&[e]).unwrap().boot_id, 2)
    }
}
