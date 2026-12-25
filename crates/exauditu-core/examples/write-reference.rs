//! Writes the reference pages in `docs/reference/`.

fn main() -> std::io::Result<()> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference");
    std::fs::create_dir_all(&folder)?;
    for (name, text) in exauditu_core::reference::pages() {
        std::fs::write(folder.join(name), text)?;
        println!("docs/reference/{name}");
    }
    Ok(())
}
