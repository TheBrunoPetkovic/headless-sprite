//! Loading, rendering and saving must not panic on damaged files (deterministic mutation
//! fuzzing of the corpus). `HS_FUZZ_ROUNDS=100000 cargo test --release -p hs-render --test
//! robustness` runs a longer session.

fn corpus_files() -> Vec<Vec<u8>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|e| e == "aseprite" || e == "ase") {
                out.push(std::fs::read(p).unwrap());
            }
        }
    }
    out
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

#[test]
fn damaged_files_do_not_panic() {
    let files = corpus_files();
    assert!(files.len() > 40);
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut loaded = 0;
    let rounds: usize = std::env::var("HS_FUZZ_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3000);
    for round in 0..rounds {
        let mut data = files[round % files.len()].clone();
        match rng.below(4) {
            // Flip a few bytes.
            0 => {
                for _ in 0..1 + rng.below(8) {
                    let i = rng.below(data.len());
                    data[i] ^= 1 << rng.below(8);
                }
            }
            // Truncate.
            1 => data.truncate(rng.below(data.len())),
            // Overwrite a size or count field area with extreme values.
            2 => {
                let i = rng.below(data.len().saturating_sub(4));
                let v: u32 = [0, 1, 0x7fff_ffff, 0xffff_ffff, 0x10000][rng.below(5)];
                data[i..i + 4].copy_from_slice(&v.to_le_bytes());
            }
            // Random garbage after a valid header.
            _ => {
                let keep = 128.min(data.len());
                data.truncate(keep);
                for _ in 0..rng.below(512) {
                    data.push(rng.next() as u8);
                }
            }
        }
        let r = std::panic::catch_unwind(|| {
            if let Ok(s) = hs_core::Sprite::from_bytes(&data) {
                // Whatever loads must also be safe to render and save.
                for f in 0..s.frames.len().min(4) {
                    hs_render::render_frame(&s, f, &hs_render::RenderOptions::default());
                }
                let _ = s.to_bytes();
                true
            } else {
                false
            }
        });
        match r {
            Ok(true) => loaded += 1,
            Ok(false) => {}
            Err(_) => panic!("panic on mutated input (round {round})"),
        }
    }
    eprintln!("{loaded} of {rounds} damaged files still loaded");
}
