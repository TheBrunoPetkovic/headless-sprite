//! Every corpus file survives load → save → load with the same model.

use std::path::{Path, PathBuf};

use hs_core::Sprite;

fn corpus_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut out = Vec::new();
    for dir in [
        "third-party/aseprite-test-data/1.2.25/_src",
        "third-party/aseprite-sprites",
        "generated",
    ] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "aseprite") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn save_and_reload_keeps_the_model() {
    let files = corpus_files();
    assert!(files.len() > 40);
    let mut skipped = Vec::new();
    for path in files {
        let a = Sprite::open(&path).unwrap();
        let bytes = match a.to_bytes() {
            Ok(b) => b,
            Err(e) => {
                skipped.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let b = Sprite::from_bytes(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(a, b, "{}", path.display());
        // And once more: the second save must be byte-identical.
        assert_eq!(bytes, b.to_bytes().unwrap(), "{}", path.display());
    }
    eprintln!("skipped: {skipped:?}");
    assert!(skipped.is_empty(), "{skipped:?}");
}
