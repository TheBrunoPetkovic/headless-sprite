//! Python module `headless_sprite`.
//!
//! ```python
//! import headless_sprite as hs
//! s = hs.Sprite.open("hero.aseprite")
//! print(s.info()["tags"])
//! open("frame0.png", "wb").write(s.render_png(0, scale=4))
//! s.run_lua('app.useTool{ tool="pencil", color=Color(255,0,0), points={Point(0,0)} }')
//! s.save("edited.aseprite")
//! hs.run(["-b", "hero.aseprite", "--sheet", "sheet.png", "--data", "sheet.json"])
//! ```

#[pyo3::pymodule]
mod headless_sprite {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use hs_core::ColorMode;
    use hs_render::{RenderOptions, RgbaImage, render_frame};
    use pyo3::exceptions::{PyRuntimeError, PyValueError};
    use pyo3::prelude::*;
    use pyo3::types::PyBytes;

    fn rt(e: impl std::fmt::Display) -> PyErr {
        PyRuntimeError::new_err(e.to_string())
    }

    /// Runs `hsprite` with command-line arguments (without the program name), for example
    /// `run(["-b", "in.aseprite", "--save-as", "out.png"])`.
    #[pyfunction]
    fn run(args: Vec<String>) -> PyResult<()> {
        hs_cli::run(&args).map_err(|e| rt(e.message))
    }

    /// A sprite (`.aseprite` document) in memory.
    #[pyclass]
    struct Sprite {
        inner: hs_core::Sprite,
        filename: String,
    }

    impl Sprite {
        fn rendered(&self, frame: usize, scale: f64) -> PyResult<RgbaImage> {
            if frame >= self.inner.frames.len() {
                return Err(PyValueError::new_err(format!(
                    "no frame {frame} (the sprite has {})",
                    self.inner.frames.len()
                )));
            }
            if !(scale > 0.0 && scale <= 64.0) {
                return Err(PyValueError::new_err("scale must be between 0 and 64"));
            }
            let img = render_frame(&self.inner, frame, &RenderOptions::default());
            Ok(if scale == 1.0 { img } else { img.scale(scale) })
        }
    }

    #[pymethods]
    impl Sprite {
        /// A new empty sprite with one layer. `color_mode`: rgb, grayscale or indexed.
        #[new]
        #[pyo3(signature = (width, height, color_mode = "rgb"))]
        fn new(width: u32, height: u32, color_mode: &str) -> PyResult<Self> {
            let mode = match color_mode {
                "rgb" | "rgba" => ColorMode::Rgba,
                "grayscale" | "gray" => ColorMode::Grayscale,
                "indexed" => ColorMode::Indexed,
                other => return Err(PyValueError::new_err(format!("unknown color mode {other}"))),
            };
            if width == 0 || height == 0 || width > 65535 || height > 65535 {
                return Err(PyValueError::new_err("width and height must be 1..=65535"));
            }
            let mut inner = hs_core::Sprite::new(width, height, mode);
            if mode == ColorMode::Indexed {
                inner.palette = vec![hs_core::Rgba::new(0, 0, 0, 255)];
            }
            inner
                .add_layer("Layer 1", hs_core::LayerKind::Image, None)
                .map_err(rt)?;
            Ok(Self {
                inner,
                filename: "Sprite.aseprite".into(),
            })
        }

        /// Opens an `.aseprite` / `.ase` file.
        #[staticmethod]
        fn open(path: PathBuf) -> PyResult<Self> {
            Ok(Self {
                inner: hs_core::Sprite::open(&path).map_err(rt)?,
                filename: path.to_string_lossy().into_owned(),
            })
        }

        /// Parses `.aseprite` bytes.
        #[staticmethod]
        fn from_bytes(data: &[u8]) -> PyResult<Self> {
            Ok(Self {
                inner: hs_core::Sprite::from_bytes(data).map_err(rt)?,
                filename: "Sprite.aseprite".into(),
            })
        }

        #[getter]
        fn width(&self) -> u32 {
            self.inner.width
        }

        #[getter]
        fn height(&self) -> u32 {
            self.inner.height
        }

        #[getter]
        fn color_mode(&self) -> &'static str {
            self.inner.color_mode.name()
        }

        #[getter]
        fn frame_count(&self) -> usize {
            self.inner.frames.len()
        }

        /// Frame durations in milliseconds.
        #[getter]
        fn durations(&self) -> Vec<u32> {
            self.inner.frames.iter().map(|f| f.duration_ms).collect()
        }

        /// Layer paths, bottom to top.
        #[getter]
        fn layers(&self) -> Vec<String> {
            (0..self.inner.layers.len())
                .map(|i| self.inner.layer_path(i))
                .collect()
        }

        /// Tags as (name, from, to, direction), frames 0-based.
        #[getter]
        fn tags(&self) -> Vec<(String, usize, usize, &'static str)> {
            self.inner
                .tags
                .iter()
                .map(|t| (t.name.clone(), t.from, t.to, t.direction.name()))
                .collect()
        }

        /// A rendered frame as PNG bytes, optionally zoomed (nearest neighbour).
        #[pyo3(signature = (frame = 0, scale = 1.0))]
        fn render_png<'py>(
            &self,
            py: Python<'py>,
            frame: usize,
            scale: f64,
        ) -> PyResult<Bound<'py, PyBytes>> {
            let img = self.rendered(frame, scale)?;
            let bytes = hs_export::encode_png(&img).map_err(rt)?;
            Ok(PyBytes::new(py, &bytes))
        }

        /// A rendered frame as raw RGBA bytes (`width * height * 4`).
        #[pyo3(signature = (frame = 0))]
        fn render_rgba<'py>(&self, py: Python<'py>, frame: usize) -> PyResult<Bound<'py, PyBytes>> {
            let img = self.rendered(frame, 1.0)?;
            Ok(PyBytes::new(py, &img.data))
        }

        /// Saves as `.aseprite`.
        fn save(&mut self, path: PathBuf) -> PyResult<()> {
            let mut copy = self.inner.clone();
            copy.trim_cels();
            copy.save(&path).map_err(rt)?;
            self.filename = path.to_string_lossy().into_owned();
            Ok(())
        }

        /// The sprite as `.aseprite` bytes.
        fn to_bytes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
            let mut copy = self.inner.clone();
            copy.trim_cels();
            Ok(PyBytes::new(py, &copy.to_bytes().map_err(rt)?))
        }

        /// Runs a Lua script (Aseprite API subset) with this sprite as `app.activeSprite`;
        /// keeps its changes and returns what it printed.
        #[pyo3(signature = (code, params = None))]
        fn run_lua(
            &mut self,
            code: &str,
            params: Option<BTreeMap<String, String>>,
        ) -> PyResult<String> {
            let out = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
            let sink = out.clone();
            let opts = hs_script::ScriptOptions {
                params: params.unwrap_or_default(),
                cli: Some(std::rc::Rc::new(|a: &[String]| {
                    hs_cli::run(a).map_err(|e| e.message)
                })),
                out: Box::new(move |s| sink.borrow_mut().push_str(s)),
            };
            let sprites = vec![hs_script::OpenSprite {
                sprite: self.inner.clone(),
                filename: self.filename.clone(),
            }];
            let result = hs_script::run(code, "run_lua", opts, sprites).map_err(rt)?;
            if let Some(s) = result.into_iter().next() {
                self.inner = s.sprite;
                self.filename = s.filename;
            }
            let printed = out.borrow().clone();
            Ok(printed)
        }

        fn __repr__(&self) -> String {
            format!(
                "<Sprite {}x{} {} {} frame(s)>",
                self.inner.width,
                self.inner.height,
                self.inner.color_mode.name(),
                self.inner.frames.len()
            )
        }
    }
}
