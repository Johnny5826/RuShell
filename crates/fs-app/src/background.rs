use gpui::RenderImage;
use std::sync::Arc;
use std::{path::Path, thread::JoinHandle};

#[derive(PartialEq)]
struct Key {
    file: String,
    blur: u32,
    shade: u8,
}
struct Decoded {
    file: String,
    image: image::RgbImage,
}
struct Prepared {
    source: Decoded,
    image: Arc<RenderImage>,
}

#[derive(Default)]
pub struct Background {
    key: Option<Key>,
    source: Option<Decoded>,
    worker: Option<JoinHandle<Option<Prepared>>>,
    texture: Option<Arc<RenderImage>>,
}

impl Background {
    pub fn pending(&self) -> bool {
        self.worker.is_some()
    }

    /// Only one decode can be running. Skip intermediate slider positions and
    /// keep the decoded source around for subsequent blur and shade changes.
    pub fn get(
        &mut self,
        assets: &Path,
        name: &str,
        blur: i32,
        shade: u8,
    ) -> Option<Arc<RenderImage>> {
        if let Some(worker) = self.worker.take() {
            if !worker.is_finished() {
                self.worker = Some(worker);
                return self.texture.clone();
            }
            self.texture = worker.join().ok().flatten().map(|prepared| {
                self.source = Some(prepared.source);
                prepared.image
            });
        }
        let key = Key {
            file: name.into(),
            blur: blur.clamp(0, 10) as u32,
            shade: shade.min(100),
        };
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            if !matches!(
                name,
                "bg1.jpg" | "bg2.jpg" | "bg3.jpg" | "bg4.jpg" | "bg5.jpg"
            ) {
                self.texture = None;
                return None;
            }
            let path = assets.join("images").join(name);
            let prev = self.source.take().filter(|s| s.file == name);
            if prev.is_none() {
                self.texture = None;
            }
            let file = name.to_owned();
            let factor = 1 + blur.clamp(0, 10) as u32;
            let brightness = 100 - shade.min(100) as u16;
            self.worker = std::thread::Builder::new()
                .name("background-image".into())
                .spawn(move || {
                    let source = match prev {
                        Some(source) => source,
                        None => {
                            let image = image::open(path).ok()?.thumbnail(2048, 2048).into_rgb8();
                            Decoded { file, image }
                        }
                    };
                    let (w, h) = source.image.dimensions();
                    // Bilinear GPU sampling scales the blurred thumbnail to the viewport.
                    let mut rgb = if factor == 1 {
                        source.image.clone()
                    } else {
                        image::imageops::thumbnail(
                            &source.image,
                            (w / factor).max(1),
                            (h / factor).max(1),
                        )
                    };
                    for channel in rgb.as_mut() {
                        *channel = (*channel as u16 * brightness / 100) as u8;
                    }
                    let image =
                        fs_ui_kit::render_image(image::DynamicImage::ImageRgb8(rgb).into_rgba8());
                    Some(Prepared { source, image })
                })
                .ok();
        }
        self.texture.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_builtin_paths_caches_and_recovers() {
        use std::time::Duration;
        let mut cache = Background::default();
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        assert!(cache.get(&assets, "../bg1.jpg", 1, 20).is_none());
        let mut load = |blur, shade| {
            let start = std::time::Instant::now();
            loop {
                let texture = cache.get(&assets, "bg1.jpg", blur, shade);
                if cache.worker.is_none() {
                    break texture.unwrap();
                }
                assert!(start.elapsed() < Duration::from_secs(25));
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let first = load(3, 30);
        assert!(Arc::ptr_eq(&first, &load(3, 30)));
        assert!(load(10, 60).size(0).width < first.size(0).width);
    }
}
