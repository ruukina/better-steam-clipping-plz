//! Windows용 실행 파일에 아이콘을 넣는다.

use std::path::Path;

const ICONS: &str = "assets/icon";
const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={ICONS}");
    // 빌드하는 PC가 아니라 앱이 실행될 PC가 Windows인지 본다.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }

    let images = SIZES.map(|size| {
        let path = format!("{ICONS}/{size}.png");
        std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    });
    let icon = Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("icon.ico");
    std::fs::write(&icon, ico(&images)).unwrap();

    let name = "Better Steam Clipping Plz";
    winresource::WindowsResource::new()
        .set_icon(icon.to_str().unwrap())
        // 작업 관리자와 파일 속성에 보이는 이름.
        .set("FileDescription", name)
        .set("ProductName", name)
        .compile()
        .unwrap();
}

/// PNG들을 `.ico` 파일 하나로 묶는다.
fn ico(images: &[Vec<u8>; SIZES.len()]) -> Vec<u8> {
    let count = SIZES.len() as u16;
    let mut entries: Vec<u8> = [0, 1, count].iter().flat_map(|n| n.to_le_bytes()).collect();
    let mut offset = 6 + 16 * u32::from(count);
    for (size, image) in SIZES.iter().zip(images) {
        // 한 바이트에 들어가지 않는 256은 0으로 적는다.
        let side = *size as u8;
        let length = image.len() as u32;
        entries.extend([side, side, 0, 0, 1, 0, 32, 0]);
        entries.extend(length.to_le_bytes());
        entries.extend(offset.to_le_bytes());
        offset += length;
    }
    entries.extend(images.iter().flatten());
    entries
}
