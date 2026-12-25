//! Writes the reference pages in `docs/reference/`, and the tables inside the guides in
//! `docs/`.

use exauditu_core::reference::{fill_tables, pages};
use std::{fs, io, path::Path};

fn main() -> io::Result<()> {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    fs::create_dir_all(docs.join("reference"))?;
    for (name, text) in pages() {
        fs::write(docs.join("reference").join(name), text)?;
        println!("docs/reference/{name}");
    }
    for file in fs::read_dir(&docs)? {
        let path = file?.path();
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let before = fs::read_to_string(&path)?;
        let after = fill_tables(&before)
            .map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?;
        if after != before {
            fs::write(&path, after)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}
