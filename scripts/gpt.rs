// Enclose a small QEMU vvfat filesystem in a disposable GPT disk.
use std::fs;
fn crc(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ if c & 1 == 1 { 0xedb88320 } else { 0 }
        }
    }
    !c
}
fn main() {
    let fat = fs::read("fat.img").unwrap();
    assert_eq!(fat.len() % 512, 0);
    let last = 2048 + fat.len() / 512 + 32;
    let mut disk = vec![0u8; 512 * (last + 1)];
    disk[450] = 0xee;
    disk[454] = 1;
    disk[458..462].copy_from_slice(&(last as u32).to_le_bytes());
    disk[510..512].copy_from_slice(&[85, 170]);
    let mut table = vec![0u8; 16384];
    table[..16].copy_from_slice(&[
        0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
    ]);
    table[16..32].fill(42);
    table[32..40].copy_from_slice(&2048u64.to_le_bytes());
    table[40..48].copy_from_slice(&((last - 33) as u64).to_le_bytes());
    for (here, other, entries) in [(1, last, 2), (last, 1, last - 32)] {
        let h = &mut disk[here * 512..][..92];
        h[..8].copy_from_slice(b"EFI PART");
        h[10] = 1;
        h[12] = 92;
        for (p, v) in [
            (24, here),
            (32, other),
            (40, 34),
            (48, last - 33),
            (72, entries),
        ] {
            h[p..p + 8].copy_from_slice(&(v as u64).to_le_bytes())
        }
        h[56..72].fill(99);
        h[80] = 128;
        h[84] = 128;
        h[88..].copy_from_slice(&crc(&table).to_le_bytes());
        let hash = crc(h);
        h[16..20].copy_from_slice(&hash.to_le_bytes());
        disk[entries * 512..][..table.len()].copy_from_slice(&table);
    }
    disk[2048 * 512..][..fat.len()].copy_from_slice(&fat);
    fs::write("test.img", disk).unwrap()
}
