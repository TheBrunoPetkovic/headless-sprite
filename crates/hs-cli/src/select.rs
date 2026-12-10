//! Shared layer and frame selection used by both CLI styles.

use hs_core::Sprite;
use hs_render::RenderOptions;

use crate::{CliError, CliResult};

/// Which layers and frames of one sprite take part in an export.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub layers: Vec<String>,
    pub ignore_layers: Vec<String>,
    pub all_layers: bool,
    pub tag: Option<String>,
    pub frame_range: Option<(usize, usize)>,
    pub one_frame: bool,
}

impl Selection {
    /// Resolves layer names to render options.
    pub fn render_options(&self, sprite: &Sprite) -> CliResult<RenderOptions> {
        let resolve = |names: &[String]| -> CliResult<Vec<usize>> {
            let mut out = Vec::new();
            for n in names {
                let found = sprite.find_layers(n);
                if found.is_empty() {
                    return Err(CliError::runtime(format!("layer '{n}' not found")));
                }
                out.extend(found);
            }
            Ok(out)
        };
        Ok(RenderOptions {
            include_hidden: self.all_layers,
            only_layers: if self.layers.is_empty() {
                None
            } else {
                Some(resolve(&self.layers)?)
            },
            exclude_layers: resolve(&self.ignore_layers)?,
        })
    }

    /// Frame indices to export, in order.
    pub fn frames(&self, sprite: &Sprite) -> CliResult<Vec<usize>> {
        let n = sprite.frames.len();
        if n == 0 {
            return Ok(Vec::new());
        }
        if self.one_frame {
            return Ok(vec![0]);
        }
        let (mut from, mut to) = (0, n - 1);
        if let Some(name) = &self.tag {
            let tag = sprite
                .find_tag(name)
                .ok_or_else(|| CliError::runtime(format!("tag '{name}' not found")))?;
            from = tag.from;
            to = tag.to;
        }
        if let Some((a, b)) = self.frame_range {
            from = from.max(a);
            to = to.min(b);
        }
        if from > to || from >= n {
            return Ok(Vec::new());
        }
        Ok((from..=to.min(n - 1)).collect())
    }
}

/// Parses `from,to`.
pub fn parse_range(s: &str) -> CliResult<(usize, usize)> {
    let (a, b) = s
        .split_once(',')
        .ok_or_else(|| CliError::usage(format!("--frame-range expects from,to (got '{s}')")))?;
    let p = |v: &str| {
        v.trim()
            .parse::<usize>()
            .map_err(|_| CliError::usage(format!("invalid frame number '{v}'")))
    };
    Ok((p(a)?, p(b)?))
}

/// Parses a positive scale factor.
pub fn parse_scale(s: &str) -> CliResult<f64> {
    match s.parse::<f64>() {
        Ok(f) if f > 0.0 && f.is_finite() => Ok(f),
        _ => Err(CliError::usage(format!("invalid scale '{s}'"))),
    }
}
