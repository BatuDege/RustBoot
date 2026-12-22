//! One read-only HID snapshot supplements events queued by the firmware.
use super::*;
use uefi_raw::protocol::usb::{
    DataDirection, DeviceRequest, InterfaceDescriptor, UsbTransferStatus, io::UsbIoProtocol,
};
#[repr(transparent)]
#[unsafe_protocol(UsbIoProtocol::GUID)]
struct Usb(UsbIoProtocol);

fn query(io: &mut UsbIoProtocol, index: u8, request: u8, value: u16, data: &mut [u8]) -> bool {
    let mut packet = DeviceRequest {
        request_type: 0xa1,
        request,
        value,
        index: index.into(),
        length: data.len() as u16,
    };
    let mut status = UsbTransferStatus::empty();
    // Synchronous control read, bounded by the supplied slice and a 30 ms timeout.
    let result = unsafe {
        (io.control_transfer)(
            io,
            &mut packet,
            DataDirection::DATA_IN,
            30,
            data.as_mut_ptr().cast(),
            data.len(),
            &mut status,
        )
    };
    result == Status::SUCCESS && status.is_empty()
}

pub fn held(c: &Config) -> Option<String> {
    for h in boot::find_handles::<Usb>().ok()? {
        let Some(mut p) = protocol::<Usb>(h) else {
            continue;
        };
        let io = &mut p.0;
        let mut desc = core::mem::MaybeUninit::<InterfaceDescriptor>::uninit();
        // Firmware initializes the descriptor on success.
        if unsafe { (io.get_interface_descriptor)(io, desc.as_mut_ptr()) } != Status::SUCCESS {
            continue;
        }
        let d = unsafe { desc.assume_init() };
        if (
            d.interface_class,
            d.interface_subclass,
            d.interface_protocol,
        ) != (3, 1, 1)
        {
            continue;
        }
        let mut mode = [255];
        let mut report = [0; 8];
        // Never switch protocol or interpret a vendor-specific report as a boot report.
        if !query(io, d.interface_number, 3, 0, &mut mode)
            || mode != [0]
            || !query(io, d.interface_number, 1, 0x100, &mut report)
        {
            continue;
        }
        for &usage in &report[2..] {
            let k = match usage {
                4..=29 => ((usage - 4 + b'A') as char).to_string(),
                30..=38 => ((usage - 30 + b'1') as char).to_string(),
                39 => "0".into(),
                41 => "ESC".into(),
                44 => "SPACE".into(),
                58..=69 => format!("F{}", usage - 57),
                _ => continue,
            };
            if matches!(k.as_str(), "ESC" | "SPACE") || c.action(&k).is_some() {
                return Some(k);
            }
        }
    }
    None
}
