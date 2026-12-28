use crate::avatar_sharp::Sharp;
use anyhow::{Context as _, Result, bail};
use gpui::{App, RenderImage};
use image::{DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, Limits};
use serde::de::DeserializeOwned;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use voyager_contract::avatar_animation::{Canvas, Configuration, Pack, Pose, Trigger};

pub(crate) mod defaults;

const DOCUMENT_LIMIT: u64 = 1024 * 1024;
const IMAGE_BUDGET: u64 = 64 * 1024 * 1024;

pub struct Prepared {
    pub directory: PathBuf,
    pub pack: Arc<Compiled>,
    pub error: Option<String>,
}

pub struct Compiled {
    pub id: String,
    pub canvas: Canvas,
    pub poses: Vec<Drawing>,
    pub clips: Vec<Timeline>,
    pub bindings: [Option<usize>; 4],
    pub rest: usize,
    pub sharp: Sharp,
}

impl Compiled {
    pub fn release_images(&self, cx: &mut App) {
        let mut images = HashSet::new();
        for pose in &self.poses {
            if images.insert(pose.image.id) {
                cx.drop_image(Arc::clone(&pose.image), None);
            }
        }
        for image in self.sharp.drain() {
            cx.drop_image(image, None);
        }
    }
}

#[derive(Clone)]
pub struct Drawing {
    pub image: Arc<RenderImage>,
    pub image_size: [u32; 2],
    pub pose: Pose,
}

pub struct Timeline {
    pub from: usize,
    pub steps: Vec<TimedPose>,
    pub easing: [f32; 4],
    pub duration_ms: u64,
}

pub struct TimedPose {
    pub from: usize,
    pub pose: usize,
    pub start_ms: u64,
    pub fade_ms: u32,
    pub end_ms: u64,
}

fn basename(name: &str, extension: &str) -> Result<()> {
    let suffix = format!(".{extension}");
    let stem = name
        .strip_suffix(&suffix)
        .context("Unsupported asset filename")?;
    if stem.is_empty()
        || !stem
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        bail!("Asset names must be basenames containing letters, digits, underscores or hyphens");
    }
    Ok(())
}

fn document<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let mut bytes = Vec::new();
    File::open(path)
        .with_context(|| format!("Opening {}", path.display()))?
        .take(DOCUMENT_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > DOCUMENT_LIMIT {
        bail!("Animation document exceeds 1 MiB");
    }
    serde_json::from_slice(&bytes).with_context(|| format!("Reading {}", path.display()))
}

fn image(source: impl BufRead + Seek, remaining: &mut u64) -> Result<Arc<RenderImage>> {
    let mut reader = ImageReader::with_format(source, ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(*remaining);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    let bytes = u64::from(width) * u64::from(height) * 4;
    *remaining = remaining
        .checked_sub(bytes)
        .context("Animation images exceed 64 MiB decoded RGBA")?;
    let mut pixels = DynamicImage::from_decoder(decoder)?.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

fn compile(
    configuration: &Configuration,
    pack: Pack,
    decode: impl Fn(&str, &mut u64) -> Result<Arc<RenderImage>>,
) -> Result<Compiled> {
    if configuration.version != 1 || pack.version != 1 || pack.id.is_empty() {
        bail!("Animation format must be version 1 with a nonempty pack id");
    }
    if pack
        .canvas
        .size
        .iter()
        .any(|size| *size == 0 || *size > 4096)
        || pack
            .canvas
            .anchor
            .iter()
            .zip(pack.canvas.size)
            .any(|(a, size)| !a.is_finite() || *a < 0. || *a > size as f32)
    {
        bail!("Animation canvas or anchor is invalid");
    }
    if !pack.effects.is_empty() {
        bail!("Native animation effects are not supported");
    }
    let mut remaining = IMAGE_BUDGET;
    let mut files = BTreeMap::new();
    let mut images = BTreeMap::new();
    for (id, filename) in &pack.images {
        basename(filename, "png")?;
        if !files.contains_key(filename) {
            let decoded = decode(filename, &mut remaining)
                .with_context(|| format!("Loading animation image {filename}"))?;
            files.insert(filename.clone(), decoded);
        }
        images.insert(
            id.as_str(),
            Arc::clone(files.get(filename).context("Missing decoded image")?),
        );
    }
    let names: BTreeMap<_, _> = pack
        .poses
        .keys()
        .enumerate()
        .map(|(index, name)| (name.as_str(), index))
        .collect();
    let pose_index = |name: &str| {
        names
            .get(name)
            .copied()
            .with_context(|| format!("Unknown animation pose {name}"))
    };
    let rest = pose_index(&configuration.rest_pose)?;
    let mut poses = Vec::with_capacity(pack.poses.len());
    for (name, pose) in &pack.poses {
        let image = images
            .get(pose.image.as_str())
            .context("Pose names an unknown image")?;
        let image_size = image.size(0);
        let size = [u32::from(image_size.width), u32::from(image_size.height)];
        let [x, y, width, height] = pose.rect;
        if width == 0
            || height == 0
            || x.checked_add(width).is_none_or(|end| end > size[0])
            || y.checked_add(height).is_none_or(|end| end > size[1])
            || !pose.scale.is_finite()
            || pose.scale <= 0.
            || !(pose.scale * width as f32).is_finite()
            || !(pose.scale * height as f32).is_finite()
            || size
                .iter()
                .any(|dimension| !(*dimension as f32 * pose.scale * 256.).is_finite())
            || pose
                .anchor
                .iter()
                .zip([width, height])
                .any(|(a, limit)| !a.is_finite() || *a < 0. || *a > limit as f32)
        {
            bail!("Animation pose {name} has invalid bounds, anchor or scale");
        }
        poses.push(Drawing {
            image: Arc::clone(image),
            image_size: size,
            pose: pose.clone(),
        });
    }
    let clip_names: BTreeMap<_, _> = pack
        .clips
        .keys()
        .enumerate()
        .map(|(index, name)| (name.as_str(), index))
        .collect();
    let mut clips = Vec::with_capacity(pack.clips.len());
    for (name, clip) in &pack.clips {
        if clip.steps.is_empty()
            || !clip.effects.is_empty()
            || clip
                .easing
                .iter()
                .any(|value| !value.is_finite() || !(0. ..=1.).contains(value))
        {
            bail!("Animation clip {name} is empty or uses unsupported easing/effects");
        }
        let from = pose_index(&clip.from)?;
        let mut previous = from;
        let mut duration_ms = 0_u64;
        let mut steps = Vec::with_capacity(clip.steps.len());
        for step in &clip.steps {
            let pose = pose_index(&step.pose)?;
            let end_ms = duration_ms
                .checked_add(u64::from(step.fade_ms) + u64::from(step.hold_ms))
                .context("Animation duration overflow")?;
            steps.push(TimedPose {
                from: previous,
                pose,
                start_ms: duration_ms,
                fade_ms: step.fade_ms,
                end_ms,
            });
            previous = pose;
            duration_ms = end_ms;
        }
        if duration_ms == 0
            || Instant::now()
                .checked_add(Duration::from_millis(duration_ms))
                .is_none()
        {
            bail!("Animation clip {name} must have a finite positive supported duration");
        }
        clips.push(Timeline {
            from,
            steps,
            easing: clip.easing,
            duration_ms,
        });
    }
    let binding = |trigger| {
        configuration
            .triggers
            .clip(trigger)
            .map(|name| {
                clip_names
                    .get(name)
                    .copied()
                    .with_context(|| format!("Unknown trigger clip {name}"))
            })
            .transpose()
    };
    let bindings = [
        binding(Trigger::Hover)?,
        binding(Trigger::Click)?,
        binding(Trigger::Dock)?,
        binding(Trigger::Undock)?,
    ];
    Ok(Compiled {
        id: pack.id,
        canvas: pack.canvas,
        poses,
        clips,
        bindings,
        rest,
        sharp: Sharp::default(),
    })
}

pub fn load(directory: &Path) -> Result<Arc<Compiled>> {
    let configuration: Configuration = document(&directory.join("configuration.json"))?;
    basename(&configuration.pack, "json")?;
    let pack = document(&directory.join(&configuration.pack))?;
    Ok(Arc::new(compile(
        &configuration,
        pack,
        |name, remaining| image(BufReader::new(File::open(directory.join(name))?), remaining),
    )?))
}

fn seed(path: &Path, bytes: &[u8]) -> Result<()> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => file.write_all(bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn shipped(name: &str, remaining: &mut u64) -> Result<Arc<RenderImage>> {
    image(Cursor::new(defaults::source(name)?), remaining)
}

pub fn prepare(directory: &Path) -> Result<Prepared> {
    let (configuration, pack) = defaults::pack();
    let attempt = || -> Result<Arc<Compiled>> {
        fs::create_dir_all(directory)?;
        for name in pack.images.values() {
            seed(&directory.join(name), defaults::source(name)?)?;
        }
        seed(
            &directory.join("pack.json"),
            &serde_json::to_vec_pretty(&pack)?,
        )?;
        seed(
            &directory.join("configuration.json"),
            &serde_json::to_vec_pretty(&configuration)?,
        )?;
        seed(
            &directory.join("pack.schema.json"),
            include_bytes!("../../contract/generated/avatar/avatarAnimationPack.schema.json"),
        )?;
        seed(
            &directory.join("configuration.schema.json"),
            include_bytes!(
                "../../contract/generated/avatar/avatarAnimationConfiguration.schema.json"
            ),
        )?;
        load(directory)
    };
    let (pack, error) = match attempt() {
        Ok(pack) => (pack, None),
        Err(error) => (
            Arc::new(compile(&configuration, pack, shipped)?),
            Some(format!("Avatar animations: {error:#}")),
        ),
    };
    Ok(Prepared {
        directory: directory.to_path_buf(),
        pack,
        error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pack_is_finite_shared_and_validated() {
        let (configuration, pack) = defaults::pack();
        let loaded = compile(&configuration, pack.clone(), shipped).unwrap();
        let float = &loaded.clips[loaded.bindings[2].unwrap()];
        assert_eq!(float.duration_ms, 2000);
        assert_eq!(loaded.clips[loaded.bindings[0].unwrap()].duration_ms, 3632);
        assert_eq!(loaded.bindings[1], None);
        assert_eq!(loaded.bindings[3], None);
        assert!(
            loaded
                .poses
                .iter()
                .filter(|p| p.pose.image == "rest")
                .all(|p| Arc::ptr_eq(&p.image, &loaded.poses[loaded.rest].image))
        );
        let mut bad = pack.clone();
        bad.poses.get_mut("rest").unwrap().rect[2] = 513;
        assert!(compile(&configuration, bad, shipped).is_err());
        let mut bad = configuration.clone();
        bad.triggers.dock = Some("missing".into());
        assert!(compile(&bad, pack.clone(), shipped).is_err());
        let mut bad = pack.clone();
        let pose = bad.poses.get_mut("rest").unwrap();
        pose.rect = [0, 0, 1, 1];
        pose.anchor = [0., 0.];
        pose.scale = 1e38;
        assert!(compile(&configuration, bad, shipped).is_err());
        let mut bad = pack.clone();
        bad.clips.get_mut("float").unwrap().effects.push(());
        assert!(compile(&configuration, bad, shipped).is_err());
        let mut bad = pack;
        bad.images.insert("bad".into(), "../idle.png".into());
        assert!(compile(&configuration, bad, shipped).is_err());
    }
    #[test]
    fn rgba_budget_is_checked_for_rgb_images_and_corrupt_png_is_refused() {
        let path = std::env::temp_dir().join(format!(
            "voyager-animation-budget-{}.png",
            std::process::id()
        ));
        image::RgbImage::new(8, 8).save(&path).unwrap();
        let mut budget = 255;
        let open = || BufReader::new(File::open(&path).unwrap());
        let refusal = image(open(), &mut budget).unwrap_err().to_string();
        assert!(refusal.contains("decoded RGBA"), "{refusal}");
        fs::write(&path, b"not PNG").unwrap();
        assert!(image(open(), &mut budget).is_err());
        fs::remove_file(path).unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("voyager-avatar-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        directory
    }

    fn grey_png(width: u32, height: u32) -> Vec<u8> {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        let mut bytes = Vec::new();
        image::GrayImage::new(width, height)
            .write_with_encoder(PngEncoder::new_with_quality(
                &mut bytes,
                CompressionType::Fast,
                FilterType::NoFilter,
            ))
            .unwrap();
        bytes
    }

    fn pack_of_images(files: &[(&str, &str)]) -> (Configuration, Pack) {
        let (mut configuration, mut pack) = defaults::pack();
        configuration.triggers = Default::default();
        pack.images = files
            .iter()
            .map(|(id, file)| ((*id).into(), (*file).into()))
            .collect();
        pack.poses = [(
            "rest".to_owned(),
            Pose {
                image: files[0].0.into(),
                rect: [0, 0, 1, 1],
                anchor: [0., 0.],
                scale: 1.,
            },
        )]
        .into();
        pack.clips.clear();
        (configuration, pack)
    }

    fn modified(path: &Path) -> std::time::SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    fn files_in(directory: &Path) -> Vec<PathBuf> {
        let mut files: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        files
    }

    #[test]
    fn a_second_start_writes_none_of_the_seeded_files_again() {
        let directory = scratch("seed-once");
        assert!(prepare(&directory).unwrap().error.is_none());
        let seeded = files_in(&directory);
        assert!(seeded.len() >= 8);
        let old = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000);
        for path in &seeded {
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let bytes: Vec<_> = seeded.iter().map(|path| fs::read(path).unwrap()).collect();
        assert!(prepare(&directory).unwrap().error.is_none());
        assert_eq!(files_in(&directory), seeded);
        for (path, bytes) in seeded.iter().zip(bytes) {
            assert_eq!(modified(path), old, "{} was written again", path.display());
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_personal_edit_keeps_its_bytes_at_the_next_start_even_when_it_cannot_load() {
        let directory = scratch("personal-edit");
        prepare(&directory).unwrap();
        let pack = directory.join("pack.json");
        let edited = fs::read_to_string(&pack)
            .unwrap()
            .replace("voyager-default", "mine");
        fs::write(&pack, &edited).unwrap();
        let second = prepare(&directory).unwrap();
        assert!(second.error.is_none());
        assert_eq!(second.pack.id, "mine");
        assert_eq!(fs::read_to_string(&pack).unwrap(), edited);
        let configuration = directory.join("configuration.json");
        fs::write(&configuration, b"not json").unwrap();
        let third = prepare(&directory).unwrap();
        assert!(third.error.is_some());
        assert_eq!(third.pack.id, "voyager-default");
        assert_eq!(fs::read(&configuration).unwrap(), b"not json");
        assert_eq!(fs::read_to_string(&pack).unwrap(), edited);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn an_animation_document_may_be_1_mib_and_no_larger() {
        let mib = 1024 * 1024_u64;
        let directory = scratch("document-limit");
        prepare(&directory).unwrap();
        for name in ["configuration.json", "pack.json"] {
            let path = directory.join(name);
            let original = fs::read(&path).unwrap();
            let padded = |length: u64| {
                let mut bytes = original.clone();
                bytes.resize(length as usize, b' ');
                bytes
            };
            fs::write(&path, padded(mib)).unwrap();
            load(&directory).unwrap();
            fs::write(&path, padded(mib + 1)).unwrap();
            let refusal = load(&directory).err().unwrap().to_string();
            assert!(refusal.contains("exceeds 1 MiB"), "{name}: {refusal}");
            fs::write(&path, original).unwrap();
        }
        load(&directory).unwrap();
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn png_dimensions_are_limited_to_4096_per_axis() {
        let decode =
            |width, height| image(Cursor::new(grey_png(width, height)), &mut (1 << 30)).map(drop);
        decode(4096, 1).unwrap();
        decode(1, 4096).unwrap();
        assert!(decode(4097, 1).is_err());
        assert!(decode(1, 4097).is_err());
    }

    #[test]
    fn distinct_images_share_one_64_mib_decoded_budget() {
        let half = grey_png(4096, 2048);
        let tiny = grey_png(1, 1);
        let decode = |name: &str, remaining: &mut u64| {
            let bytes = if name == "c.png" { &tiny } else { &half };
            image(Cursor::new(bytes.clone()), remaining)
        };
        let (configuration, pack) = pack_of_images(&[("a", "a.png"), ("b", "b.png")]);
        compile(&configuration, pack, decode).unwrap();
        let (configuration, pack) =
            pack_of_images(&[("a", "a.png"), ("b", "b.png"), ("c", "c.png")]);
        let refusal = compile(&configuration, pack, decode).err().unwrap();
        assert!(format!("{refusal:#}").contains("c.png"), "{refusal:#}");
    }

    #[test]
    fn a_file_named_by_several_images_is_decoded_once_against_the_budget() {
        let half = grey_png(4096, 2048);
        let decoded = std::cell::Cell::new(0);
        let (configuration, pack) =
            pack_of_images(&[("a", "a.png"), ("b", "a.png"), ("c", "a.png")]);
        let loaded = compile(&configuration, pack, |_, remaining| {
            decoded.set(decoded.get() + 1);
            image(Cursor::new(half.clone()), remaining)
        })
        .unwrap();
        assert_eq!(decoded.get(), 1);
        assert_eq!(loaded.poses.len(), 1);
    }

    #[test]
    fn only_version_1_of_the_configuration_and_of_the_pack_is_accepted() {
        let (configuration, pack) = defaults::pack();
        compile(&configuration, pack.clone(), shipped).unwrap();
        for version in [0, 2] {
            let mut bad = configuration.clone();
            bad.version = version;
            let refusal = compile(&bad, pack.clone(), shipped).err().unwrap();
            assert!(refusal.to_string().contains("version 1"), "{refusal}");
            let mut bad = pack.clone();
            bad.version = version;
            let refusal = compile(&configuration, bad, shipped).err().unwrap();
            assert!(refusal.to_string().contains("version 1"), "{refusal}");
        }
    }

    #[test]
    fn full_image_geometry_must_stay_finite_with_a_256_fold_margin_over_the_native_size() {
        let (configuration, pack) = defaults::pack();
        let native = 512_f32;
        let compiled = |scale: f32| {
            let mut pack = pack.clone();
            pack.poses.get_mut("rest").unwrap().scale = scale;
            compile(&configuration, pack, shipped)
        };
        let largest = f32::MAX / (native * 256.);
        compiled(largest * 0.9).unwrap();
        let refusal = compiled(largest * 1.5).err().unwrap();
        assert!(refusal.to_string().contains("rest"), "{refusal}");
    }
}
