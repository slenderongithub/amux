// Embeds assets/{icons,avatars,textures,fonts} into the binary as one lookup table, so the app is
// a single file and adding an icon is just adding an SVG.
use std::{env, fs, path::Path};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    println!("cargo:rerun-if-changed=assets");
    let mut entries = Vec::new();
    for dir in ["icons", "avatars", "textures", "fonts"] {
        let Ok(rd) = fs::read_dir(root.join(dir)) else { continue };
        let mut files: Vec<_> = rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file()).collect();
        files.sort();
        for p in files {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if name.starts_with('.') || name.ends_with(".txt") || name.starts_with("LICENSE") {
                continue;
            }
            entries.push(format!("    (\"{dir}/{name}\", include_bytes!(\"{}\")),", p.display()));
        }
    }
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("assets.rs");
    fs::write(out, format!("pub static ASSETS: &[(&str, &[u8])] = &[\n{}\n];\n", entries.join("\n"))).unwrap();
}
