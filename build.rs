//! Puts the icon into the program. A `.res` file is simple enough to write here, so no resource compiler is needed.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=assets/oxide7.ico");
    let Ok(ico) = fs::read("assets/oxide7.ico") else { return };
    let mut out = vec![0u8; 32];
    out[4] = 32;
    out[8..16].copy_from_slice(&[0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    let mut add = |kind: u16, id: u16, data: &[u8]| {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes());
        for v in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0x1010, 0x0409, 0, 0, 0, 0] { out.extend((v as u16).to_le_bytes()); }
        out.extend(data);
        while out.len() % 4 != 0 { out.push(0); }
    };
    let u32_at = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
    let mut group = ico[..6].to_vec();
    for i in 0..ico[4] as usize {
        let e = 6 + 16 * i;
        let (len, at) = (u32_at(e + 8), u32_at(e + 12));
        add(3, i as u16 + 1, &ico[at..at + len]);
        group.extend(&ico[e..e + 12]);
        group.extend((i as u16 + 1).to_le_bytes());
    }
    add(14, 1, &group);
    let file = Path::new(&env::var("OUT_DIR").unwrap()).join("icon.res");
    fs::write(&file, out).unwrap();
    println!("cargo:rustc-link-arg-bins={}", file.display());
}
