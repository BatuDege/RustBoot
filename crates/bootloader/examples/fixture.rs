#![no_std]
#![no_main]
// Only used on a disposable QEMU disk with a dedicated partition signature.
extern crate alloc;
use common::*;
use uefi::{
    prelude::*,
    println,
    proto::{BootPolicy, device_path::DevicePath, loaded_image::LoadedImage},
    runtime::{VariableAttributes, VariableVendor},
};
#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();
    let image = boot::image_handle();
    let info = boot::open_protocol_exclusive::<LoadedImage>(image).unwrap();
    if let Some(tag) = info.load_options_as_bytes()
        && matches!(tag, b"LINUX" | b"WINDOWS")
    {
        println!("HANDOFF {}", core::str::from_utf8(tag).unwrap());
        boot::stall(3000000);
        return Status::SUCCESS;
    }
    let volume = info.device().unwrap();
    drop(info);
    let dp = boot::open_protocol_exclusive::<DevicePath>(volume).unwrap();
    let mut path = dp.as_bytes().to_vec();
    drop(dp);
    path.truncate(path.len() - 4);
    let Some(hd) = path.get(path.len().saturating_sub(42)..) else {
        return Status::ABORTED;
    };
    if hd.len() != 42 || hd[..4] != [4, 1, 42, 0] || hd[24..40] != [42; 16] {
        return Status::ABORTED;
    }
    let vendor = &VariableVendor::GLOBAL_VARIABLE;
    let attrs = VariableAttributes::from_bits_truncate(7);
    let mut order = runtime::get_variable_boxed(cstr16!("BootOrder"), vendor)
        .unwrap()
        .0
        .into_vec();
    for (id, name, file, tag) in [
        (0x7771u16, cstr16!("Boot7771"), r"\EFI\win.efi", "WINDOWS"),
        (0x7772, cstr16!("Boot7772"), r"\EFI\linux.efi", "LINUX"),
    ] {
        if runtime::get_variable_boxed(name, vendor).is_ok() {
            return Status::ABORTED;
        }
        let node = file_node(file);
        let mut record = alloc::vec![1, 0, 0, 0];
        record.extend(((42 + node.len()) as u16).to_le_bytes());
        record.extend(utf(tag));
        record.extend(hd);
        record.extend(node);
        record.extend(tag.as_bytes());
        runtime::set_variable(name, vendor, attrs, &record).unwrap();
        order.extend(id.to_le_bytes());
    }
    runtime::set_variable(cstr16!("BootOrder"), vendor, attrs, &order).unwrap();
    path.extend(file_node(OWN));
    let child = boot::load_image(
        image,
        boot::LoadImageSource::FromDevicePath {
            device_path: <&DevicePath>::try_from(path.as_slice()).unwrap(),
            boot_policy: BootPolicy::ExactMatch,
        },
    )
    .unwrap();
    println!("FIXTURE READY");
    boot::start_image(child).unwrap();
    Status::SUCCESS
}
