//! Builds Ferrite's Windows icon into the program, with no resource compiler needed.

include!("src/logo.rs");

const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 128];

fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for value in [0xFFFF, kind, 0xFFFF, id] {
        out.extend(value.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes());
    out.extend(0x1010u16.to_le_bytes());
    out.extend(0x0409u16.to_le_bytes());
    out.extend([0u8; 8]);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn icon_image(size: u32) -> Vec<u8> {
    let rgba = logo_rgba(size);
    let mask_row = (size as usize).div_ceil(32) * 4;
    let mut dib = Vec::new();
    for value in [40, size, size * 2, 1 | (32 << 16), 0, size * size * 4, 0, 0, 0, 0] {
        dib.extend(value.to_le_bytes());
    }
    for row in rgba.chunks_exact(size as usize * 4).rev() {
        for pixel in row.chunks_exact(4) {
            dib.extend([pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }
    dib.resize(dib.len() + mask_row * size as usize, 0);
    dib
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/logo.rs");
    let mut res = vec![0u8; 8];
    res[4] = 32;
    res.extend([0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.resize(32, 0);

    let mut group = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    for (index, size) in SIZES.into_iter().enumerate() {
        let image = icon_image(size);
        let id = index as u16 + 1;
        group.extend([size as u8, size as u8, 0, 0]);
        group.extend(1u16.to_le_bytes());
        group.extend(32u16.to_le_bytes());
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        resource(&mut res, 3, id, &image);
    }
    resource(&mut res, 14, 1, &group);

    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("ferrite-icon.res");
    std::fs::write(&path, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
