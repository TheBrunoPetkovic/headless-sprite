//! Aseprite-compatible file-name templates (`--filename-format`, `--save-as` placeholders).
//!
//! Behaviour is taken from the public CLI documentation and observed output; open questions are
//! listed in `docs/decisions/0002-filenames.md` and will be settled by the golden corpus.

use std::path::{Path, PathBuf};

/// Values available to a file-name template.
#[derive(Clone, Debug, Default)]
pub struct FilenameContext {
    /// Full path of the source sprite file.
    pub source: PathBuf,
    /// Layer name, for split-layer exports.
    pub layer: Option<String>,
    /// Name of the group that contains the layer.
    pub group: Option<String>,
    /// Tag that contains the frame.
    pub tag: Option<String>,
    /// Slice name, for split-slice exports.
    pub slice: Option<String>,
    /// Frame index (0-based).
    pub frame: usize,
    /// Frame index relative to the start of `tag` (0-based).
    pub tag_frame: usize,
    /// Frame duration in milliseconds.
    pub duration: u32,
    /// Output path, used for `{path}`, `{name}` and `{extension}` when exporting.
    pub output: Option<PathBuf>,
}

/// Expands `{title}`, `{name}`, `{fullname}`, `{path}`, `{extension}`, `{layer}`, `{group}`,
/// `{tag}`, `{slice}`, `{duration}`, `{frame}` and `{tagframe}`.
///
/// `{frame}` and `{tagframe}` accept a number suffix that sets the start value and zero padding:
/// `{frame001}` gives `001`, `002`, …; `{frame0}` and `{frame}` count from 0.
pub fn expand_template(template: &str, ctx: &FilenameContext) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let key = &after[..close];
        match replace_key(key, ctx) {
            Some(v) => out.push_str(&v),
            None => {
                out.push('{');
                out.push_str(key);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

fn replace_key(key: &str, ctx: &FilenameContext) -> Option<String> {
    let file_part = |p: &Path, f: fn(&Path) -> Option<&std::ffi::OsStr>| {
        f(p).map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let main = ctx.output.as_deref().unwrap_or(&ctx.source);
    Some(match key {
        "title" => file_part(&ctx.source, Path::file_stem),
        "fullname" => main.to_string_lossy().into_owned(),
        "path" => main
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        "name" => file_part(main, Path::file_name),
        "extension" => file_part(main, Path::extension),
        "layer" => ctx.layer.clone().unwrap_or_default(),
        "group" => ctx.group.clone().unwrap_or_default(),
        "tag" => ctx.tag.clone().unwrap_or_default(),
        "slice" => ctx.slice.clone().unwrap_or_default(),
        "duration" => ctx.duration.to_string(),
        _ => {
            if let Some(n) = key.strip_prefix("tagframe") {
                numbered(n, ctx.tag_frame)?
            } else {
                numbered(key.strip_prefix("frame")?, ctx.frame)?
            }
        }
    })
}

/// `""` → plain number from 0; `"001"` → start 1, width 3.
fn numbered(spec: &str, index: usize) -> Option<String> {
    if spec.is_empty() {
        return Some(index.to_string());
    }
    if !spec.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let start: usize = spec.parse().ok()?;
    Some(format!("{:0width$}", start + index, width = spec.len()))
}

/// Path for frame number `index` (0-based) of a multi-frame `--save-as` export.
///
/// * If the path contains `{frame…}` placeholders they are expanded by [`expand_template`].
/// * Otherwise, if the file stem ends in digits (`walk01.png`), they set the start value and
///   padding (`walk01.png`, `walk02.png`, …).
/// * Otherwise the 1-based frame number is appended to the stem (`walk1.png`, `walk2.png`, …).
pub fn sequence_path(path: &Path, index: usize) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let digits = stem.len() - stem.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let new_stem = if digits > 0 {
        let (head, num) = stem.split_at(stem.len() - digits);
        let start: usize = num.parse().unwrap_or(0);
        format!("{head}{:0width$}", start + index, width = digits)
    } else {
        format!("{stem}{}", index + 1)
    };
    path.with_file_name(format!("{new_stem}{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> FilenameContext {
        FilenameContext {
            source: PathBuf::from("art/hero.aseprite"),
            layer: Some("Body".into()),
            tag: Some("walk".into()),
            frame: 2,
            tag_frame: 1,
            duration: 100,
            ..Default::default()
        }
    }

    #[test]
    fn expands_known_keys() {
        assert_eq!(
            expand_template("{title}-{layer}-{tag}-{frame}.png", &ctx()),
            "hero-Body-walk-2.png"
        );
        assert_eq!(expand_template("{frame001}", &ctx()), "003");
        assert_eq!(expand_template("{tagframe00}", &ctx()), "01");
        assert_eq!(
            expand_template("{title} {frame}.{extension}", &ctx()),
            "hero 2.aseprite"
        );
    }

    #[test]
    fn unknown_keys_are_kept() {
        assert_eq!(expand_template("a{nope}b{", &ctx()), "a{nope}b{");
    }

    #[test]
    fn sequence_numbering() {
        let p = Path::new("out/walk.png");
        assert_eq!(sequence_path(p, 0), PathBuf::from("out/walk1.png"));
        assert_eq!(sequence_path(p, 9), PathBuf::from("out/walk10.png"));
        let p = Path::new("img000.png");
        assert_eq!(sequence_path(p, 0), PathBuf::from("img000.png"));
        assert_eq!(sequence_path(p, 12), PathBuf::from("img012.png"));
        let p = Path::new("frame01.png");
        assert_eq!(sequence_path(p, 1), PathBuf::from("frame02.png"));
    }
}
