// Projects live in ~/Library/Application Support/Rayna (or Liemo): one JSON file per project plus a
// card thumbnail, and one record per imported media file. Imports are copied into `imports/` so
// TemporaryItems screenshots and moved files keep working after relaunch.

use crate::model::store::{default_tracks, project_end, sample_clips};
use crate::model::types::{AssetType, Clip, Track};
use crate::render::canvas::to_straight;
use anyhow::Result;
use image::ImageEncoder;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tiny_skia::Pixmap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub duration: f64,
    pub clip_count: usize,
    pub clips: Vec<Clip>,
    pub tracks: Vec<Track>,
    /// Imported media this project uses (ids into the media store).
    pub pool: Vec<String>,
    /// Canvas format (see model::format). Older projects are landscape.
    #[serde(default = "crate::model::format::default_format")]
    pub format: String,
    /// Pixel size for a custom format (width, height).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// Short side of the default export, in pixels.
    #[serde(default = "default_resolution")]
    pub resolution: u32,
    #[serde(default = "default_background")]
    pub background: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<crate::model::types::Marker>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "inPoint")]
    pub in_point: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "outPoint")]
    pub out_point: Option<f64>,
    /// Folders imported whole: new files in them join the media pool when the project opens.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub watch: Vec<PathBuf>,
}

fn default_fps() -> u32 {
    30
}
fn default_resolution() -> u32 {
    1080
}
fn default_background() -> String {
    "#000000".into()
}

/// A design canvas for a pixel size: the same shape, with a 720-unit short side.
pub fn design_canvas(w: u32, h: u32) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    if w <= h { (720.0, (720.0 * h / w).round()) } else { ((720.0 * w / h).round(), 720.0) }
}
/// "1080 × 1350" → "4:5"; ratios that don't reduce neatly become "1.85:1".
pub fn ratio_key(w: u32, h: u32) -> String {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let g = gcd(w.max(1), h.max(1));
    let (a, b) = (w.max(1) / g, h.max(1) / g);
    if a <= 32 && b <= 32 {
        format!("{a}:{b}")
    } else if w >= h {
        format!("{:.2}:1", w as f32 / h as f32)
    } else {
        format!("1:{:.2}", h as f32 / w as f32)
    }
}

impl ProjectRecord {
    /// An editing session for this project, with `pool` as its media.
    pub fn store(&self, pool: Vec<String>) -> crate::model::store::Store {
        let mut s = crate::model::store::Store::new(self.name.clone(), self.clips.clone(), self.tracks.clone(), pool);
        s.markers = self.markers.clone();
        s.in_out = (self.in_point, self.out_point);
        s
    }
    /// Take the session's edit back into the record.
    pub fn take(&mut self, s: &crate::model::store::Store) {
        self.name = s.name.clone();
        self.clips = s.clips.clone();
        self.tracks = s.tracks.clone();
        self.pool = s.pool.clone();
        self.markers = s.markers.clone();
        (self.in_point, self.out_point) = s.in_out;
        self.duration = crate::model::store::project_end(&self.clips);
        self.clip_count = self.clips.len();
    }
    pub fn env(&self) -> crate::model::time::Env {
        let (w, h) = match (self.format.as_str(), self.size) {
            ("custom", Some([pw, ph])) => design_canvas(pw, ph),
            _ => {
                let f = crate::model::format::format(&self.format);
                (f.w, f.h)
            }
        };
        let [r, g, b] = crate::render::canvas::hex_rgb(&self.background).map(|v| v as u8);
        crate::model::time::Env { w, h, fps: self.fps.clamp(1, 240) as f64, bg: [r, g, b] }
    }
    /// Export aspect key for this project's shape.
    pub fn aspect_key(&self) -> String {
        match (self.format.as_str(), self.size) {
            ("custom", Some([w, h])) => ratio_key(w, h),
            _ => crate::model::format::format(&self.format).aspect.into(),
        }
    }
    pub fn format_label(&self) -> String {
        match (self.format.as_str(), self.size) {
            ("custom", Some([w, h])) => format!("Custom {w} × {h}"),
            _ => crate::model::format::format(&self.format).name.into(),
        }
    }
}

#[derive(Clone)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub duration: f64,
    pub clip_count: usize,
    pub thumb: Option<PathBuf>,
    pub format: String,
    pub label: String,
    pub aspect: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRecord {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: AssetType,
    pub name: String,
    pub sub: String,
    pub dur: f64,
    pub path: PathBuf,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub has_audio: bool,
}

pub fn root() -> PathBuf {
    // RAYNA_DATA points tests (or a second profile) at another folder.
    if let Ok(dir) = std::env::var("RAYNA_DATA") {
        return PathBuf::from(dir);
    }
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Rayna")
}
fn projects_dir() -> PathBuf {
    root().join("projects")
}
fn media_dir() -> PathBuf {
    root().join("media")
}
pub fn project_thumb_path(id: &str) -> PathBuf {
    projects_dir().join(format!("{id}.jpg"))
}
pub fn media_thumb_path(id: &str) -> PathBuf {
    media_dir().join(format!("{id}.jpg"))
}
fn imports_dir() -> PathBuf {
    root().join("imports")
}
/// Where a copied import lives: `imports/{id}.{ext}`.
pub fn media_import_path(id: &str, ext: &str) -> PathBuf {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let ext = if ext.is_empty() { "bin" } else { &ext };
    imports_dir().join(format!("{id}.{ext}"))
}
/// Copy `src` into Liemo's imports folder under `id`. Returns the stable path to use in MediaRecord.
/// If `src` is already inside our imports folder, it is left as-is.
pub fn ingest_media(src: &Path, id: &str) -> Result<PathBuf> {
    let imports = imports_dir();
    std::fs::create_dir_all(&imports)?;
    if src.starts_with(&imports) {
        return Ok(src.to_path_buf());
    }
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("bin");
    let dest = media_import_path(id, ext);
    // Same id re-imported: replace the previous copy.
    let _ = std::fs::remove_file(&dest);
    std::fs::copy(src, &dest).map_err(|e| anyhow::anyhow!("Couldn't keep a copy of {}: {e}", src.file_name().and_then(|s| s.to_str()).unwrap_or("that file")))?;
    Ok(dest)
}
/// Write decoded photo pixels as a PNG under imports (when the original can't be copied).
pub fn save_media_png(id: &str, pm: &Pixmap) -> Result<PathBuf> {
    std::fs::create_dir_all(imports_dir())?;
    let dest = media_import_path(id, "png");
    let rgba = to_straight(pm);
    let mut out = vec![];
    image::codecs::png::PngEncoder::new(&mut out).write_image(&rgba, pm.width(), pm.height(), image::ExtendedColorType::Rgba8)?;
    write_atomic(&dest, &out)?;
    Ok(dest)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
pub fn new_id() -> String {
    format!("{}{}", crate::media::import::radix36(now_ms() as u64), crate::media::import::radix36(crate::media::import::rand_u32() as u64 % 2176782336))
}

/// Write via a temporary file and rename, so a crash never leaves half a project.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_jpeg(pm: &Pixmap, path: &Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let rgba = to_straight(pm);
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode(&rgb, pm.width(), pm.height(), image::ExtendedColorType::Rgb8)?;
    write_atomic(path, &out)
}
pub fn load_image(path: &Path) -> Option<Pixmap> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(crate::render::canvas::from_straight(img.as_raw(), w, h))
}

// ---------- Projects ----------
pub fn list_projects() -> Result<Vec<ProjectSummary>> {
    let dir = projects_dir();
    std::fs::create_dir_all(&dir)?;
    let mut out = vec![];
    for e in std::fs::read_dir(&dir)?.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let Ok(r) = serde_json::from_slice::<ProjectRecord>(&bytes) else { continue };
        let thumb = project_thumb_path(&r.id);
        let (label, aspect) = (r.format_label(), r.aspect_key());
        out.push(ProjectSummary {
            thumb: thumb.exists().then_some(thumb),
            id: r.id,
            name: r.name,
            created_at: r.created_at,
            updated_at: r.updated_at,
            duration: r.duration,
            clip_count: r.clip_count,
            label,
            aspect,
            format: r.format,
        });
    }
    Ok(out)
}
pub fn get_project(id: &str) -> Option<ProjectRecord> {
    let bytes = std::fs::read(projects_dir().join(format!("{id}.json"))).ok()?;
    serde_json::from_slice(&bytes).ok()
}
pub fn put_project(p: &ProjectRecord) -> Result<()> {
    write_atomic(&projects_dir().join(format!("{}.json", p.id)), &serde_json::to_vec(p)?)
}
pub fn delete_project(id: &str) -> Result<()> {
    let p = get_project(id);
    std::fs::remove_file(projects_dir().join(format!("{id}.json")))?;
    let _ = std::fs::remove_file(project_thumb_path(id));
    if let Some(p) = p {
        collect_media(&p.pool);
    }
    Ok(())
}
pub fn rename_project(id: &str, name: &str) -> Result<()> {
    if let Some(mut p) = get_project(id) {
        p.name = name.to_string();
        p.updated_at = now_ms();
        put_project(&p)?;
    }
    Ok(())
}
pub fn duplicate_project(id: &str) -> Result<Option<String>> {
    let Some(p) = get_project(id) else { return Ok(None) };
    let copy = ProjectRecord { id: new_id(), name: format!("{} copy", p.name), created_at: now_ms(), updated_at: now_ms(), ..p };
    put_project(&copy)?;
    let _ = std::fs::copy(project_thumb_path(id), project_thumb_path(&copy.id));
    Ok(Some(copy.id))
}

// ---------- Media ----------
pub fn put_media(m: &MediaRecord) -> Result<()> {
    write_atomic(&media_dir().join(format!("{}.json", m.id)), &serde_json::to_vec(m)?)
}
pub fn get_media(id: &str) -> Option<MediaRecord> {
    let bytes = std::fs::read(media_dir().join(format!("{id}.json"))).ok()?;
    let mut m: MediaRecord = serde_json::from_slice(&bytes).ok()?;
    if !m.path.exists() {
        // The app bundle moves on every iOS update too; its sounds may be in older projects.
        let found = relocate(&m.path, &root())
            .or_else(|| std::env::var_os("RAYNA_BUNDLE").and_then(|b| relocate(&m.path, Path::new(&b))));
        if let Some(found) = found {
            m.path = found;
            let _ = put_media(&m);
        }
    }
    Some(m)
}

/// A file the app keeps that moved with the app's own folder. iOS gives an app a new container
/// path on updates and restores (`…/Application/<new id>/…`), so a saved absolute path goes stale
/// while the file is still there. Look for the old path's tail (longest first, at least the file
/// and its folder) under the data folder and the few folders above it, the container's own.
pub fn relocate(old: &Path, root: &Path) -> Option<PathBuf> {
    let parts: Vec<_> = old.components().skip(1).collect();
    for base in root.ancestors().take(5) {
        for k in (2..parts.len()).rev() {
            let candidate: PathBuf = base.join(parts[parts.len() - k..].iter().collect::<PathBuf>());
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Forget media records no remaining project uses. The files themselves are left alone.
fn collect_media(candidates: &[String]) {
    let used: std::collections::HashSet<String> = std::fs::read_dir(projects_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|b| serde_json::from_slice::<ProjectRecord>(&b).ok())
        .flat_map(|p| p.pool)
        .collect();
    for id in candidates.iter().filter(|id| !used.contains(*id)) {
        if let Some(m) = get_media(id) {
            if m.path.starts_with(imports_dir()) {
                let _ = std::fs::remove_file(&m.path);
            }
        }
        let _ = std::fs::remove_file(media_dir().join(format!("{id}.json")));
        let _ = std::fs::remove_file(media_thumb_path(id));
    }
}

pub fn relative_time(ts: i64) -> String {
    let s = ((now_ms() - ts) as f64 / 1000.0).round() as i64;
    if s < 45 {
        return "just now".into();
    }
    let m = (s as f64 / 60.0).round() as i64;
    if m < 60 {
        return format!("{m} min ago");
    }
    let h = (m as f64 / 60.0).round() as i64;
    if h < 24 {
        return format!("{h} hr ago");
    }
    let d = (h as f64 / 24.0).round() as i64;
    if d < 7 {
        return if d == 1 { "yesterday".into() } else { format!("{d} days ago") };
    }
    // Older: a date, like "5 Nov" (with the year when it isn't this one).
    let days = ts / 86_400_000;
    let (y, mo, dd) = civil(days);
    let (ny, ..) = civil(now_ms() / 86_400_000);
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if y == ny { format!("{dd} {}", MON[mo as usize - 1]) } else { format!("{dd} {} {y}", MON[mo as usize - 1]) }
}
/// Days since 1970-01-01 → (year, month, day).
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// ---------- New projects ----------
/// Everything the New project dialog sets.
#[derive(Clone)]
pub struct NewProject {
    pub format: String,
    pub size: Option<[u32; 2]>,
    pub fps: u32,
    pub resolution: u32,
    pub background: String,
}
impl NewProject {
    pub fn of(format: &str) -> Self {
        NewProject { format: format.into(), size: None, fps: 30, resolution: 1080, background: "#000000".into() }
    }
}

pub fn create_project(sample: bool, name: Option<String>, np: &NewProject) -> anyhow::Result<String> {
    let mut p = ProjectRecord {
        id: new_id(),
        name: String::new(),
        created_at: 0,
        updated_at: 0,
        duration: 0.0,
        clip_count: 0,
        clips: vec![],
        tracks: default_tracks(),
        pool: vec![],
        format: np.format.clone(),
        size: if np.format == "custom" { np.size } else { None },
        fps: np.fps,
        resolution: np.resolution,
        background: np.background.clone(),
        markers: vec![],
        in_point: None,
        out_point: None,
        watch: vec![],
    };
    // The sample's titles are laid out for the project's canvas and frame rate.
    let env = p.env();
    let clips = if sample {
        let old = crate::model::time::env();
        crate::model::time::set_env(env);
        let c = sample_clips();
        crate::model::time::set_env(old);
        c
    } else {
        vec![]
    };
    let now = now_ms();
    p.name = name.unwrap_or_else(|| if sample { "Nature reel".into() } else { "Untitled project".into() });
    p.created_at = now;
    p.updated_at = now;
    p.duration = project_end(&clips);
    p.clip_count = clips.len();
    p.clips = clips;
    put_project(&p)?;
    Ok(p.id)
}


#[cfg(test)]
mod relocate_tests {
    use super::relocate;

    #[test]
    fn finds_media_after_the_app_folder_moves() {
        let tmp = std::env::temp_dir().join(format!("liemo-relocate-{}", std::process::id()));
        // Today's container, with the file the old path named.
        let root = tmp.join("Application/NEW-ID/Library/Application Support/Liemo");
        std::fs::create_dir_all(root.join("imports")).unwrap();
        std::fs::write(root.join("imports/Song.m4a"), b"x").unwrap();
        std::fs::create_dir_all(tmp.join("Application/NEW-ID/Documents")).unwrap();
        std::fs::write(tmp.join("Application/NEW-ID/Documents/clip.mov"), b"x").unwrap();

        let old = std::path::Path::new("/var/mobile/Containers/Data/Application/OLD-ID/Library/Application Support/Liemo/imports/Song.m4a");
        assert_eq!(relocate(old, &root), Some(root.join("imports/Song.m4a")));
        // Outside the data folder but still inside the app's container.
        let old = std::path::Path::new("/var/mobile/Containers/Data/Application/OLD-ID/Documents/clip.mov");
        assert_eq!(relocate(old, &root), Some(tmp.join("Application/NEW-ID/Documents/clip.mov")));
        // Really gone stays gone.
        let old = std::path::Path::new("/var/mobile/Containers/Data/Application/OLD-ID/Library/Application Support/Liemo/imports/gone.png");
        assert_eq!(relocate(old, &root), None);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
