// SPDX-License-Identifier: MPL-2.0

//! Gives the Windows executables their icon.
//!
//! GPUI's Windows backend loads icon resource 1 from the executable for every
//! window it opens, and the shell shows the same resource for the file. The
//! resource is written here as a compiled resource file, which the MSVC linker
//! accepts as an input, so the build needs no resource compiler and no build
//! dependency. Other linkers take no such file; a build for them has no icon.

use std::{env, fs, path::PathBuf};

/// Square sizes of the packaged icon, smallest first.
const SIZES: [u32; 5] = [16, 32, 64, 128, 256];
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
/// The identifier GPUI asks for.
const GROUP: u16 = 1;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let windows = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|environment| environment == "msvc");
    if !(windows && msvc) {
        return;
    }
    let icons = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"))
        .join("../../contrib/packaging/icons");
    let images: Vec<_> = SIZES
        .iter()
        .map(|size| {
            let path = icons.join(format!("runyte-{size}.png"));
            println!("cargo:rerun-if-changed={}", path.display());
            let image = fs::read(&path).unwrap_or_else(|error| {
                panic!("cannot read icon {}: {error}", path.display());
            });
            assert_eq!(
                png_size(&image),
                Some((*size, *size)),
                "{} is not a {size} pixel square PNG",
                path.display()
            );
            image
        })
        .collect();
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("output directory")).join("icon.res");
    fs::write(&output, resources(&images)).expect("write icon resource");
    println!(
        "cargo:rustc-link-arg-bin=runyte-desktop={}",
        output.display()
    );
    // The launcher is what a person starts from Explorer, so it shows the
    // same icon. It is a target only when its feature is enabled.
    if env::var_os("CARGO_FEATURE_APP_LAUNCHER").is_some() {
        println!(
            "cargo:rustc-link-arg-bin=runyte-app-launcher={}",
            output.display()
        );
    }
}

/// Width and height from a PNG's leading header chunk.
fn png_size(image: &[u8]) -> Option<(u32, u32)> {
    let header = image.strip_prefix(PNG_SIGNATURE)?;
    if header.get(4..8)? != b"IHDR" {
        return None;
    }
    let field = |at: usize| Some(u32::from_be_bytes(header.get(at..at + 4)?.try_into().ok()?));
    Some((field(8)?, field(12)?))
}

/// A compiled resource file holding each image and the group that names them.
fn resources(images: &[Vec<u8>]) -> Vec<u8> {
    let mut file = Vec::new();
    // Every such file begins with one empty resource.
    resource(&mut file, 0, 0, 0, &[]);
    // Icon group: reserved, type 1 (icon), count, then one entry per image.
    let mut group = Vec::new();
    group.extend(0u16.to_le_bytes());
    group.extend(1u16.to_le_bytes());
    group.extend(
        u16::try_from(images.len())
            .expect("icon count")
            .to_le_bytes(),
    );
    for (index, (image, size)) in images.iter().zip(SIZES).enumerate() {
        let identifier = u16::try_from(index + 1).expect("icon identifier");
        // The shell reads PNG images in an icon since Windows Vista.
        resource(&mut file, RT_ICON, identifier, 0x1010, image);
        // A side of 256 pixels is written as zero.
        let side = u8::try_from(size).unwrap_or(0);
        group.extend([side, side, 0, 0]);
        group.extend(1u16.to_le_bytes()); // planes
        group.extend(32u16.to_le_bytes()); // bits per pixel
        group.extend(u32::try_from(image.len()).expect("icon size").to_le_bytes());
        group.extend(identifier.to_le_bytes());
    }
    resource(&mut file, RT_GROUP_ICON, GROUP, 0x1030, &group);
    file
}

/// Appends one resource with a numeric type and name, padded to four bytes.
fn resource(file: &mut Vec<u8>, kind: u16, name: u16, memory_flags: u16, data: &[u8]) {
    file.extend(
        u32::try_from(data.len())
            .expect("resource size")
            .to_le_bytes(),
    );
    file.extend(32u32.to_le_bytes()); // header size
    for identifier in [kind, name] {
        file.extend(0xffffu16.to_le_bytes());
        file.extend(identifier.to_le_bytes());
    }
    file.extend(0u32.to_le_bytes()); // data version
    file.extend(memory_flags.to_le_bytes());
    file.extend(0u16.to_le_bytes()); // language: neutral
    file.extend(0u32.to_le_bytes()); // version
    file.extend(0u32.to_le_bytes()); // characteristics
    file.extend(data);
    while !file.len().is_multiple_of(4) {
        file.push(0);
    }
}
