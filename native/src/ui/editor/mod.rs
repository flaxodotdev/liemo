// The editor window: owns the edit (Store), playback, the preview renderer, autosave, imports and
// every pointer drag. Panels are split across the files in this module.

pub(crate) mod agent_ui;
mod brand_ui;
mod captions_ui;
mod check_ui;
mod export_ui;
mod grade_ui;
mod image_ui;
mod media_ui;
mod palette_ui;
pub mod geometry;
mod inspector;
pub mod layout;
mod library;
mod menus;
mod preview;
mod record_ui;
mod timeline;
mod top_bar;

use super::prefs;

use super::app::RaynaApp;
use super::images::{self};
use super::previewer::{Job, Previewer};
use super::theme::*;
use crate::audio::AudioEngine;
use crate::media::import::{self, file_name, new_media_id};
use crate::model::assets::asset;
use crate::model::store::{accepts, default_track, Store, min_clip};
use crate::model::time::{snap_frame, tc, FPS, H, W};
use crate::model::types::*;
use crate::storage::{self, MediaRecord, ProjectRecord};
use futures::StreamExt;
use geometry::{clip_box, local_rect, to_canvas, BoxR};
use gpui::prelude::*;
use gpui::Focusable;
use gpui::{
    canvas, div, px, App, Bounds, ClipboardEntry, ClipboardItem, Context, DispatchPhase, Entity, ExternalPaths, FocusHandle, KeyDownEvent,
    Modifiers, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, SharedString, Subscription, Task, WeakEntity, Window,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::WindowExt;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Clips go on the system clipboard as text with this prefix, so they paste across windows (and
/// between the browser and native versions).
const CLIP_MARK: &str = "rayna-clip:";
/// Several clips at once: a JSON array.
const CLIPS_MARK: &str = "rayna-clips:";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Media,
    Music,
    Images,
    Overlays,
    Text,
    Effects,
    Transitions,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PayloadKind {
    Asset,
    Effect,
    Transition,
}
#[derive(Clone, Debug)]
pub struct DragPayload {
    pub kind: PayloadKind,
    pub id: String,
    pub label: String,
    pub thumb: Option<Arc<RenderImage>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DropTarget {
    Lane { track: String, time: f64, ok: bool },
    Clip(String),
    Stage,
    Pool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ClipMode {
    Move,
    Left,
    Right,
    /// Option-drag on the right edge: change the clip's speed so its footage fills the new length.
    Stretch,
    /// A Trim tool edit: ripple, roll, slip or slide.
    Trim(crate::model::trim::TrimOp),
}

/// The timeline's tool, as in Resolve: Select (A) moves and trims clips, Trim (T) ripples, rolls,
/// slips and slides, Blade (B) cuts a clip where it's clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Trim,
    Blade,
}

/// Workspace page (Resolve-style). Shares one Store; layout visibility overrides are ephemeral.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum EditorPage {
    Assemble,
    #[default]
    Edit,
    Image,
    Look,
    Sound,
    Export,
}

impl EditorPage {
    pub fn id(self) -> &'static str {
        match self {
            Self::Assemble => "assemble",
            Self::Edit => "edit",
            Self::Image => "image",
            Self::Look => "look",
            Self::Sound => "sound",
            Self::Export => "export",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Assemble => "Assemble",
            Self::Edit => "Edit",
            Self::Image => "Image",
            Self::Look => "Look",
            Self::Sound => "Sound",
            Self::Export => "Export",
        }
    }
    pub fn from_id(s: &str) -> Self {
        match s {
            "assemble" => Self::Assemble,
            "image" => Self::Image,
            "look" => Self::Look,
            "sound" => Self::Sound,
            "export" => Self::Export,
            _ => Self::Edit,
        }
    }
}

/// Tools on the Image page rail (Flip is buttons, not a modal tool).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ImageTool {
    #[default]
    Select,
    Crop,
    Round,
    Cutout,
}

/// Which edge or corner of the source crop is being dragged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CropEdge {
    Left,
    Right,
    Top,
    Bottom,
    Nw,
    Ne,
    Se,
    Sw,
}

/// A clip being moved or trimmed on the timeline, and the clips moving with it.
pub struct ClipDrag {
    pub id: String,
    pub mode: ClipMode,
    pub x0: f32,
    pub y0: f32,
    pub o_start: f64,
    pub o_dur: f64,
    pub o_in: f64,
    pub o_speed: f64,
    /// Other selected clips that move along: id and start before the drag.
    pub group: Vec<(String, f64)>,
    pub pts: Vec<f64>,
    pub moved: bool,
    /// Every clip as it was when a Trim tool drag began; the edit is worked out from it.
    pub base: Vec<Clip>,
}

pub type Apply = Rc<dyn Fn(&mut Editor, f64)>;

/// What the rename field is renaming.
#[derive(Clone, Debug, PartialEq)]
pub enum Rename {
    Track(String),
    Marker(usize),
}

pub enum Drag {
    /// Resizing a panel by dragging the gap beside it.
    Resize { edge: layout::Edge, start: f32, size0: f32 },
    Slider { key: String, min: f64, max: f64, step: f64, apply: Apply, history: bool },
    Scrub { was_playing: bool },
    Clip(ClipDrag),
    /// A colour wheel's puck.
    Wheel { key: String, clip: String, uid: String, which: &'static str },
    /// Dragging out a box on empty timeline to select the clips it touches.
    Marquee { x0: f32, y0: f32, additive: bool, base: Vec<String>, moved: bool },
    StageMove { id: String, o: (f64, f64), b0: BoxR, start: (f32, f32), begun: bool },
    StageScale { id: String, s0: f64, center: (f32, f32), start: (f32, f32), begun: bool },
    StageRotate { id: String, r0: f64, center: (f32, f32), start: (f32, f32), begun: bool },
    /// Interactive source crop on the preview (Image page / Crop tool).
    StageCrop {
        id: String,
        edge: CropEdge,
        start_crop: crate::model::types::Crop,
        start: (f32, f32),
        /// Keep aspect of the kept region while dragging a corner (Shift).
        lock_aspect: bool,
        begun: bool,
    },
    Range { thumb: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Saving,
    Error,
}

pub struct Editor {
    app: WeakEntity<RaynaApp>,
    pub project: ProjectRecord,
    pub store: Store,
    pub focus: FocusHandle,
    audio: Rc<AudioEngine>,
    // Inputs
    name_input: Entity<InputState>,
    search_input: Entity<InputState>,
    text_input: Entity<TextareaState>,
    export_name: Entity<InputState>,
    /// The open searchable select (long lists: fonts, effects, transitions), its search field,
    /// highlighted row and list scroll.
    /// The AI sidebar's chat.
    pub agent: agent_ui::AgentChat,
    /// The command palette (⌘K).
    pub palette: palette_ui::Palette,
    /// The brand kit dialog, while it's open.
    pub brand_edit: Option<brand_ui::BrandEdit>,
    /// The Connect dialog for a service's API key, while it's open.
    pub connect_edit: Option<(crate::integrations::Service, Entity<InputState>)>,
    /// The design check dialog and the stock search, while open.
    pub check: Option<check_ui::CheckUi>,
    pub stock: Option<check_ui::StockUi>,
    /// Panel sizes and which panels are open.
    pub layout: layout::Layout,
    pub combo: Option<SharedString>,
    pub combo_input: Entity<InputState>,
    pub combo_hi: usize,
    pub combo_scroll: gpui::ScrollHandle,
    /// Scroll to the current choice on the next draw only (set when a list opens).
    pub combo_jump: std::cell::Cell<bool>,
    text_bound: Option<String>,
    text_focused: bool,
    _subs: Vec<Subscription>,
    // Playback
    fallback_clock: Option<(Instant, f64)>,
    // Preview
    previewer: Previewer,
    frame: Option<Arc<RenderImage>>,
    last_job: Option<(f64, u64, bool)>,
    clips_arc: Arc<Vec<Clip>>,
    tracks_arc: Arc<Vec<Track>>,
    arc_rev: u64,
    media_rev: u64,
    seen_media_rev: u64,
    // Library
    pub tab: Tab,
    pub query: String,
    // Timeline
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub snap_at: Option<f64>,
    pub dragging_clip: Option<String>,
    /// The selection box being dragged on the timeline, in window coordinates.
    pub marquee: Option<Bounds<Pixels>>,
    /// Auto captions running (status line for the Captions menu).
    pub captioning: bool,
    /// Where the last right-click on empty timeline was, for its menu.
    pub ctx_time: f64,
    /// Built-in music waveforms, made once per track.
    pub music_peaks: timeline::MusicPeaks,
    /// Preview zoom (1 = fit) and pan, in points.
    pub pv_zoom: f32,
    /// Pixel rulers along the preview's top and left edges (⇧R).
    pub rulers: bool,
    pub pv_pan: (f32, f32),
    /// The preview alone, filling the screen.
    pub cinema: bool,
    cinema_went_fullscreen: bool,
    /// Which scope shows over the preview, and its latest picture.
    pub scope: Option<crate::render::scopes::Scope>,
    pub scope_img: Option<Arc<RenderImage>>,
    last_scale: f32,
    /// Editing proxies being made, and whether the preview must reopen its videos (a proxy
    /// appeared or went, or proxies were switched).
    pub proxying: media_ui::Proxying,
    pub reset_media: bool,
    /// A track or marker being renamed, and the field for its name.
    pub renaming: Option<Rename>,
    pub rename_input: Entity<InputState>,
    // Pointer drags and geometry captured during layout
    drag: Option<Drag>,
    pub geo: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    pub drop_target: Option<DropTarget>,
    pub lib_drag: Option<DragPayload>,
    // Preview overlay
    pub hover_clip: Option<String>,
    /// Snapshot mode: a box dragged over the picture goes to the AI chat. The box being dragged,
    /// in canvas units.
    pub snap_mode: bool,
    pub snap_drag: Option<((f32, f32), (f32, f32))>,
    /// Pick-subject mode: the clip and effect a click on the picture feeds a pick point to.
    pub pick_fx: Option<(String, String)>,
    pub tool: Tool,
    /// Resolve-style workspace page.
    pub page: EditorPage,
    /// Panels toggled on pages other than Edit and Export (which use the saved layout), for this session.
    pub page_panels: std::collections::HashMap<EditorPage, (bool, bool, bool)>,
    /// Image-page tool rail.
    pub image_tool: ImageTool,
    pub stage_guides: Vec<(bool, f32)>,
    pub readout: Option<String>,
    // Saving
    pub save_state: SaveState,
    pub saved_at: i64,
    saved_rev: u64,
    save_task: Option<Task<()>>,
    // Export
    pub export: Option<export_ui::ExportUi>,
    pickers: HashMap<String, (Entity<gpui_component::color_picker::ColorPickerState>, Subscription)>,
    /// Text fields of effect parameters (a dither-text phrase), keyed by effect uid and param.
    fx_texts: HashMap<String, (Entity<InputState>, Subscription)>,
    scheduled_rev: u64,
    stage_size: (f32, f32),
    /// A take being recorded from the microphone.
    recording: Option<record_ui::Recording>,
    _wake: Task<()>,
    _ticker: Task<()>,
}


impl Editor {
    pub fn new(
        project: ProjectRecord,
        audio: Rc<AudioEngine>,
        pending: Vec<PathBuf>,
        app: WeakEntity<RaynaApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Lay out (hit-testing, text boxes, new clips) in this project's canvas on the UI thread.
        crate::model::time::set_env(project.env());
        let pool = project.pool.clone();
        // Media first, so clips that use it can draw straight away.
        let mut live_pool = vec![];
        for id in &pool {
            if let Some(rec) = storage::get_media(id) {
                let thumb = storage::load_image(&storage::media_thumb_path(id));
                import::register_media(&rec, thumb, None);
                live_pool.push(id.clone());
                Self::load_payload_bg(rec, cx);
            }
        }
        let store = project.store(live_pool);
        let focus = cx.focus_handle();

        let name_input = cx.new(|cx| InputState::new(window, cx).default_value(store.name.clone()));
        // Test hook: RAYNA_QUERY pre-fills the library search.
        let query0 = std::env::var("RAYNA_QUERY").unwrap_or_default();
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search library").default_value(query0.clone()));
        let text_input = cx.new(|cx| TextareaState::new(window, cx).rows(2));
        let export_name = cx.new(|cx| InputState::new(window, cx));
        let rename_input = cx.new(|cx| InputState::new(window, cx));
        // Test hooks: RAYNA_COMBO=<select id> opens that searchable select, RAYNA_COMBO_QUERY fills its search.
        let combo_q = std::env::var("RAYNA_COMBO_QUERY").unwrap_or_default();
        let combo_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search").default_value(combo_q));
        let agent = agent_ui::AgentChat::new(window, cx);
        let mut subs = vec![];
        subs.push(cx.subscribe_in(&agent.picker_input, window, |_: &mut Editor, _, ev: &InputEvent, _w, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&agent.input, window, |this: &mut Editor, input, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                let text = input.read(cx).value().to_string();
                this.agent_send(text, window, cx);
            }
        }));
        subs.push(cx.subscribe_in(&name_input, window, |this: &mut Editor, input, ev: &InputEvent, _w, cx| {
            if let InputEvent::Change = ev {
                this.store.name = input.read(cx).value().to_string();
                this.store.changed();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&combo_input, window, |this: &mut Editor, _, ev: &InputEvent, _w, cx| {
            if let InputEvent::Change = ev {
                this.combo_hi = 0;
                this.combo_scroll.scroll_to_item(0);
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&search_input, window, |this: &mut Editor, input, ev: &InputEvent, _w, cx| {
            if let InputEvent::Change = ev {
                this.query = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&text_input, window, |this: &mut Editor, input, ev: &InputEvent, _w, cx| match ev {
            InputEvent::Focus => {
                this.text_focused = true;
                this.store.begin_edit();
            }
            InputEvent::Blur => {
                this.text_focused = false;
                this.store.end_edit();
            }
            InputEvent::Change => {
                if let Some(id) = this.text_bound.clone() {
                    let v = input.read(cx).value().to_string();
                    if this.store.clip(&id).and_then(|c| c.text.as_ref()).map(|t| t.content != v).unwrap_or(false) {
                        this.store.update_text(&id, |t| t.content = v);
                        cx.notify();
                    }
                }
            }
            _ => {}
        }));
        subs.push(cx.subscribe_in(&rename_input, window, |this: &mut Editor, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.finish_rename(true, window, cx),
            _ => {}
        }));
        subs.push(cx.subscribe_in(&export_name, window, |this: &mut Editor, input, ev: &InputEvent, _w, cx| {
            if let InputEvent::Change = ev {
                if let Some(e) = &mut this.export {
                    e.name = input.read(cx).value().to_string();
                    cx.notify();
                }
            }
        }));

        // Finished preview frames (and finished thumbnails) wake the editor.
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let previewer = Previewer::new(tx.clone());
        library::warm_thumbs(tx);
        let wake = cx.spawn_in(window, async move |this, cx| {
            while rx.next().await.is_some() {
                let ok = this.update_in(cx, |this, window, cx| {
                    let next = this.previewer.latest.lock().take();
                    if let Some(img) = next {
                        if let Some(old) = this.frame.replace(img) {
                            cx.drop_image(old, Some(window));
                        }
                        if let Some(kind) = this.scope {
                            let pm = this.previewer.pixels.lock().clone();
                            if let Some(pm) = pm {
                                let img = crate::ui::images::to_image(&crate::render::scopes::draw(&pm, kind));
                                if let Some(old) = this.scope_img.replace(img) {
                                    cx.drop_image(old, Some(window));
                                }
                            }
                        }
                    }
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        });
        // A slow heartbeat for things that change with time (the "Saved 2 min ago" label).
        let ticker = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(30)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });

        let mut ed = Editor {
            app,
            saved_at: project.updated_at,
            project,
            store,
            focus,
            audio,
            name_input,
            search_input,
            text_input,
            export_name,
            agent: agent,
            palette: palette_ui::Palette::new(window, cx),
            brand_edit: None,
            connect_edit: None,
            check: None,
            stock: None,
            layout: layout::Layout::load(),
            combo: std::env::var("RAYNA_COMBO").ok().map(SharedString::from),
            combo_input,
            combo_hi: usize::MAX,
            combo_scroll: gpui::ScrollHandle::new(),
            combo_jump: std::cell::Cell::new(true),
            text_bound: None,
            text_focused: false,
            _subs: subs,
            fallback_clock: None,
            previewer,
            frame: None,
            last_job: None,
            clips_arc: Arc::new(vec![]),
            tracks_arc: Arc::new(vec![]),
            arc_rev: u64::MAX,
            media_rev: 0,
            seen_media_rev: 0,
            recording: None,
            tab: library::saved_tab(),
            query: query0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            snap_at: None,
            dragging_clip: None,
            marquee: None,
            captioning: false,
            ctx_time: 0.0,
            music_peaks: Default::default(),
            renaming: None,
            rename_input,
            pv_zoom: 1.0,
            rulers: crate::ui::prefs::get_str("rulers").as_deref() == Some("1"),
            pv_pan: (0.0, 0.0),
            cinema: false,
            cinema_went_fullscreen: false,
            scope: None,
            scope_img: None,
            last_scale: 1.0,
            proxying: Default::default(),
            reset_media: false,
            drag: None,
            geo: Rc::new(RefCell::new(HashMap::new())),
            drop_target: None,
            lib_drag: None,
            hover_clip: None,
            snap_mode: false,
            snap_drag: None,
            pick_fx: None,
            tool: Tool::Select,
            page_panels: Default::default(),
            page: EditorPage::from_id(&crate::ui::prefs::get_str("editorPage").unwrap_or_default()),
            image_tool: ImageTool::Select,
            stage_guides: vec![],
            readout: None,
            save_state: SaveState::Saved,
            saved_rev: 0,
            save_task: None,
            export: None,
            pickers: HashMap::new(),
            fx_texts: HashMap::new(),
            scheduled_rev: 0,
            stage_size: (0.0, 0.0),
            _wake: wake,
            _ticker: ticker,
        };
        ed.saved_rev = ed.store.rev;
        ed.scheduled_rev = ed.store.rev;
        crate::media::proxy::ENABLED.store(super::prefs::get("proxies").and_then(|v| v.as_bool()).unwrap_or(true), std::sync::atomic::Ordering::Relaxed);
        if !pending.is_empty() {
            ed.import(pending, Some((0.0, None)), cx);
        }
        ed.rescan_watched(cx);
        // New projects have no card thumbnail yet; make one once media has had a moment to load.
        if !storage::project_thumb_path(&ed.project.id).exists() && !ed.store.clips.is_empty() {
            ed.save_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let _ = this.update(cx, |this, cx| this.save_now(cx));
            }));
        }
        // Test hooks: RAYNA_TIME=<seconds> parks the playhead, RAYNA_SELECT=<n> selects the nth clip.
        if let Some(t) = std::env::var("RAYNA_TIME").ok().and_then(|v| v.parse::<f64>().ok()) {
            ed.store.time = t;
        }
        // Test hook: RAYNA_AGENT_PROMPT sends that message to the agent once the editor is up.
        if let Ok(p) = std::env::var("RAYNA_AGENT_PROMPT") {
            cx.defer_in(window, move |this: &mut Editor, window, cx| this.agent_send(p, window, cx));
        }
        // Test hook: RAYNA_SCROLL_Y=<px> scrolls the timeline down (clamped on the first frame).
        if let Some(y) = std::env::var("RAYNA_SCROLL_Y").ok().and_then(|v| v.parse::<f32>().ok()) {
            ed.scroll_y = y;
        }
        if let Some(i) = std::env::var("RAYNA_SELECT").ok().and_then(|v| v.parse::<usize>().ok()) {
            ed.store.selected = ed.store.clips.get(i).map(|c| c.id.clone());
        }
        // Test hooks: RAYNA_SCOPE=waveform|parade|vector|histogram, RAYNA_PV_ZOOM=<1–8>.
        if let Ok(v) = std::env::var("RAYNA_SCOPE") {
            use crate::render::scopes::Scope;
            ed.scope = Some(match v.as_str() {
                "parade" => Scope::Parade,
                "vector" => Scope::Vector,
                "histogram" => Scope::Histogram,
                _ => Scope::Waveform,
            });
        }
        if let Some(z) = std::env::var("RAYNA_PV_ZOOM").ok().and_then(|v| v.parse::<f32>().ok()) {
            ed.set_preview_zoom(z, None);
        }
        if let Ok(t) = std::env::var("RAYNA_TAB") {
            ed.tab = match t.as_str() {
                "effects" => Tab::Effects,
                "transitions" => Tab::Transitions,
                "text" => Tab::Text,
                "music" => Tab::Music,
                _ => ed.tab,
            };
        }
        if std::env::var("RAYNA_EXPORT").is_ok() {
            cx.defer_in(window, |this: &mut Editor, window, cx| this.open_export(window, cx));
        }
        // Test hook: RAYNA_RUN="label;label;…" runs palette commands in order, a moment apart, and
        // prints what each did to stderr.
        if let Ok(v) = std::env::var("RAYNA_RUN") {
            let steps: Vec<String> = v.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            cx.spawn_in(window, async move |this, cx| {
                for step in steps {
                    cx.background_executor().timer(Duration::from_millis(900)).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        if let Some(sel) = step.strip_prefix("select ") {
                            let ids: Vec<String> = sel.split(',').filter_map(|i| i.trim().parse::<usize>().ok()).filter_map(|i| this.store.clips.get(i).map(|c| c.id.clone())).collect();
                            this.store.select_many(ids);
                        } else {
                            let ok = this.run_command(&step, window, cx);
                            eprintln!("RUN {step}: {}", if ok { "ran" } else { "NOT FOUND" });
                        }
                        let toasts = this.store.toasts.clone();
                        eprintln!("  clips={} selected={:?} toasts={:?} chat_input={:?}", this.store.clips.len(), this.store.selection().iter().filter_map(|id| this.store.clip(id).map(|c| c.name.clone())).collect::<Vec<_>>(), toasts, this.agent.input.read(cx).value().to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        // Test hook: RAYNA_OPEN_UI=palette:<query>|brand|connect|check|stock|snap|rulers opens one of
        // the newer screens (RAYNA_STOCK_QUERY then searches stock).
        if let Ok(v) = std::env::var("RAYNA_OPEN_UI") {
            cx.defer_in(window, move |this: &mut Editor, window, cx| {
                match v.split_once(':').map(|(a, b)| (a, b.to_string())).unwrap_or((v.as_str(), String::new())) {
                    ("palette", q) => {
                        this.toggle_palette(window, cx);
                        this.palette.input.update(cx, |s, cx| s.set_value(q, window, cx));
                    }
                    ("brand", _) => this.open_brand(window, cx),
                    ("connect", _) => this.open_connect(crate::integrations::Service::ElevenLabs, window, cx),
                    ("check", _) => this.run_design_check(cx),
                    ("stock", _) => {
                        this.open_stock(window, cx);
                        if let (Ok(q), Some(st)) = (std::env::var("RAYNA_STOCK_QUERY"), this.stock.as_ref()) {
                            st.input_entity().update(cx, |s, cx| s.set_value(q, window, cx));
                            this.stock_search_now(cx);
                        }
                    }
                    ("snap", _) => {
                        this.snap_mode = true;
                        this.snap_drag = Some(((300.0, 160.0), (820.0, 470.0)));
                    }
                    ("rulers", _) => this.rulers = true,
                    _ => {}
                }
                cx.notify();
            });
        }
        window.focus(&ed.focus, cx);
        ed
    }

    fn load_payload_bg(rec: MediaRecord, cx: &mut Context<Self>) {
        let task = cx.background_spawn(async move {
            let (bitmap, _) = import::load_payload(&rec);
            (rec, bitmap)
        });
        cx.spawn(async move |this, cx| {
            let (rec, bitmap) = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(b) = bitmap {
                    crate::model::assets::update_asset(&rec.id, |a| a.bitmap = Some(Arc::new(b)));
                }
                this.media_rev += 1;
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- Navigation ----------
    /// The project's canvas, frame rate and background.
    pub fn env(&self) -> crate::model::time::Env {
        self.project.env()
    }

    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::model::time::set_env(Default::default());
        self.pause();
        self.audio.preview(None);
        self.save_now_blocking();
        if let Some(app) = self.app.upgrade() {
            cx.defer_in(window, move |_, window, cx| app.update(cx, |a, cx| a.go_home(window, cx)));
        }
    }

    // ---------- Playback ----------
    /// Where playback runs: the in-to-out range while looping, else the whole edit.
    fn play_range(&self) -> (f64, f64) {
        match self.store.in_out_range() {
            Some(r) if self.store.looping => r,
            _ => (0.0, self.store.end()),
        }
    }
    pub fn play(&mut self) {
        let (start, end) = self.play_range();
        if self.store.time >= end - 1.0 / FPS() || self.store.time < start - 1e-6 {
            self.store.time = start;
        }
        self.store.playing = true;
        self.sync_audio_timeline();
        self.audio.play(self.store.time);
        self.fallback_clock = Some((Instant::now(), self.store.time));
    }
    pub fn pause(&mut self) {
        self.store.playing = false;
        self.audio.stop();
        self.fallback_clock = None;
    }
    pub fn toggle_play(&mut self) {
        if self.store.playing {
            self.pause()
        } else {
            self.play()
        }
    }
    pub fn seek(&mut self, t: f64) {
        let end = self.store.end();
        self.store.time = t.min(end.max(1.0)).max(0.0);
        if self.store.playing {
            self.audio.play(self.store.time);
            self.fallback_clock = Some((Instant::now(), self.store.time));
        }
    }
    pub fn step(&mut self, frames: i32) {
        if self.store.playing {
            self.pause();
        }
        self.seek(snap_frame(self.store.time + frames as f64 / FPS()));
    }
    fn restart_audio(&mut self) {
        if self.store.playing {
            self.sync_audio_timeline();
            self.audio.play(self.store.time);
        }
    }
    fn sync_audio_timeline(&mut self) {
        self.refresh_arcs();
        self.audio.set_timeline(self.clips_arc.clone(), self.tracks_arc.clone());
    }
    fn refresh_arcs(&mut self) {
        if self.arc_rev != self.store.rev {
            self.clips_arc = Arc::new(self.store.clips.clone());
            self.tracks_arc = Arc::new(self.store.tracks.clone());
            self.arc_rev = self.store.rev;
        }
    }
    /// Advance the playhead from the audio clock (or wall time without an output device).
    fn tick(&mut self, window: &mut Window) {
        if !self.store.playing {
            return;
        }
        let t = self
            .audio
            .time()
            .or_else(|| self.fallback_clock.filter(|_| !self.audio.available()).map(|(at, t0)| t0 + at.elapsed().as_secs_f64()))
            .unwrap_or(self.store.time);
        let (start, end) = self.play_range();
        if t >= end {
            if self.store.looping {
                self.store.time = start;
                self.audio.play(start);
                self.fallback_clock = Some((Instant::now(), start));
            } else {
                self.store.time = (end - 1.0 / FPS()).max(0.0);
                self.pause();
            }
        } else {
            self.store.time = t;
        }
        window.request_animation_frame();
    }

    // ---------- Keyboard ----------
    fn text_entry_focused(&self, window: &Window, cx: &App) -> bool {
        self.name_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.search_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.text_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.export_name.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.rename_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.combo_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.agent.input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.agent.picker_input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.palette.input.read(cx).focus_handle(cx).contains_focused(window, cx)
            || self.brand_edit.as_ref().is_some_and(|b| b.focused(window, cx))
            || self.connect_edit.as_ref().is_some_and(|(_, i)| i.read(cx).focus_handle(cx).contains_focused(window, cx))
            || self.stock.as_ref().is_some_and(|s| s.focused(window, cx))
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.export.is_some() {
            if ev.keystroke.key == "escape" && !self.export.as_ref().map(|e| e.running()).unwrap_or(false) {
                self.export = None;
                cx.notify();
            }
            return;
        }
        if self.brand_edit.is_some() || self.connect_edit.is_some() || self.check.is_some() || self.stock.is_some() {
            if ev.keystroke.key == "escape" {
                self.brand_edit = None;
                self.connect_edit = None;
                self.check = None;
                self.stock = None;
                cx.notify();
            }
            return;
        }
        if self.text_entry_focused(window, cx) {
            if ev.keystroke.key == "escape" && self.renaming.is_some() {
                self.finish_rename(false, window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let k = ev.keystroke.key.as_str();
        let m = ev.keystroke.modifiers;
        let cmd = m.platform || m.control;
        if (cmd && k == "k") || (cmd && m.shift && k == "p") {
            self.toggle_palette(window, cx);
            cx.stop_propagation();
            return;
        }
        let s = &mut self.store;
        if k == "space" {
            self.toggle_play();
        } else if cmd {
            match k {
                // Panels, as in VS Code.
                "b" if m.alt => self.toggle_panel(layout::Edge::Inspector, cx),
                "b" => self.toggle_panel(layout::Edge::Library, cx),
                "j" => self.toggle_panel(layout::Edge::Timeline, cx),
                "i" => self.toggle_agent(cx),
                "0" => self.set_preview_zoom(1.0, None),
                "=" | "+" => self.set_preview_zoom(self.pv_zoom * 1.5, None),
                "-" => self.set_preview_zoom(self.pv_zoom / 1.5, None),
                "z" if m.shift => s.redo(),
                "z" => s.undo(),
                "y" => s.redo(),
                "d" => s.duplicate(),
                "c" => self.copy_to_clipboard(cx),
                "x" => self.cut_to_clipboard(cx),
                "a" => s.select_all(None),
                "v" => self.paste_from_clipboard(cx),
                _ => return,
            }
        } else if m.alt && matches!(k, "i" | "o" | "x") {
            // ⌥I, ⌥O, ⌥X clear the in point, the out point, or both.
            if k != "o" {
                s.set_in(None);
            }
            if k != "i" {
                s.set_out(None);
            }
        } else if m.alt {
            // Option + arrows nudge the selected picture or text on screen (Shift for 10px).
            let d = if m.shift { 10.0 } else { 1.0 };
            let dir = match k {
                "left" => (-d, 0.0),
                "right" => (d, 0.0),
                "up" => (0.0, -d),
                "down" => (0.0, d),
                _ => return,
            };
            if let Some(c) = s.selected_clip().map(|c| c.posed(s.time)).filter(|c| c.visual()) {
                if !ev.is_held {
                    s.commit();
                }
                self.set_props_now(&c.id, &[("x", c.x + dir.0), ("y", c.y + dir.1)]);
            }
        } else {
            match k {
                "s" => s.split(),
                "m" => s.toggle_marker(),
                "i" => {
                    let t = s.time;
                    s.set_in(Some(t));
                }
                "o" => {
                    let t = s.time;
                    s.set_out(Some(t));
                }
                "[" | "]" => {
                    if let Some(t) = s.marker_from(if k == "]" { 1 } else { -1 }) {
                        self.seek(t);
                    }
                }
                "delete" | "backspace" => s.remove(),
                "left" => self.step(if m.shift { -10 } else { -1 }),
                "right" => self.step(if m.shift { 10 } else { 1 }),
                "home" => self.seek(0.0),
                "end" => {
                    let e = self.store.end();
                    self.seek(e - 1.0 / FPS())
                }
                "n" => s.snap = !s.snap,
                "a" => self.set_tool(Tool::Select),
                "t" => self.set_tool(Tool::Trim),
                "b" => self.set_tool(Tool::Blade),
                "l" => s.looping = !s.looping,
                "g" => s.guides = !s.guides,
                "=" | "+" => self.zoom_by(1.25, None),
                "-" => self.zoom_by(0.8, None),
                "escape" if self.snap_mode => {
                    self.snap_mode = false;
                    self.snap_drag = None;
                }
                "escape" if self.pick_fx.is_some() => self.pick_fx = None,
                "escape" if self.cinema => self.toggle_cinema(window, cx),
                "escape" => s.select(None),
                "f" if m.shift => self.freeze_at_playhead(),
                "f" => self.toggle_cinema(window, cx),
                "r" if m.shift => self.toggle_rulers(),
                "2" if m.shift => self.zoom_to_selection(),
                "@" => self.zoom_to_selection(),
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    // ---------- Clipboard ----------
    fn write_clipboard(&mut self, cx: &mut Context<Self>) {
        let text = match self.store.clipboard.as_slice() {
            [] => return,
            [one] => serde_json::to_string(one).map(|j| format!("{CLIP_MARK}{j}")),
            many => serde_json::to_string(many).map(|j| format!("{CLIPS_MARK}{j}")),
        };
        if let Ok(t) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(t));
        }
    }
    pub fn cut_to_clipboard(&mut self, cx: &mut Context<Self>) {
        self.store.cut();
        self.write_clipboard(cx);
    }
    pub fn copy_to_clipboard(&mut self, cx: &mut Context<Self>) {
        if self.store.copy().is_some() {
            self.write_clipboard(cx);
        }
    }
    pub fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            self.store.paste(None, None);
            return;
        };
        // 1. A picture (a screenshot, a copied image) goes straight onto the timeline.
        for e in item.entries() {
            if let ClipboardEntry::Image(img) = e {
                let ext = match img.format {
                    gpui::ImageFormat::Jpeg => "jpg",
                    gpui::ImageFormat::Gif => "gif",
                    gpui::ImageFormat::Webp => "webp",
                    gpui::ImageFormat::Bmp => "bmp",
                    gpui::ImageFormat::Tiff => "tiff",
                    _ => "png",
                };
                let dir = storage::root().join("pasted");
                let _ = std::fs::create_dir_all(&dir);
                let path = dir.join(format!("Pasted image {}.{ext}", storage::new_id()));
                if std::fs::write(&path, &img.bytes).is_ok() {
                    let t = self.store.time;
                    self.import(vec![path], Some((t, None)), cx);
                    return;
                }
            }
        }
        let text = item.text().unwrap_or_default();
        // 2. Clips copied from Liemo.
        if let Some(json) = text.strip_prefix(CLIP_MARK) {
            match serde_json::from_str::<Clip>(json) {
                Ok(c) => self.store.paste(Some(vec![c]), None),
                Err(_) => self.store.toast("That clipboard content couldn't be read as a clip"),
            }
            return;
        }
        if let Some(json) = text.strip_prefix(CLIPS_MARK) {
            match serde_json::from_str::<Vec<Clip>>(json) {
                Ok(v) => self.store.paste(Some(v), None),
                Err(_) => self.store.toast("That clipboard content couldn't be read as clips"),
            }
            return;
        }
        // 3. A copied file path (from Finder's "Copy as Pathname").
        let trimmed = text.trim();
        let paths: Vec<PathBuf> = trimmed.lines().map(PathBuf::from).filter(|p| p.is_absolute() && p.exists() && import::kind_of(p).is_some()).collect();
        if !paths.is_empty() {
            let t = self.store.time;
            self.import(paths, Some((t, None)), cx);
            return;
        }
        // 4. Plain text becomes a text clip at the playhead.
        if !trimmed.is_empty() {
            let short = trimmed.chars().count() <= 40 && !trimmed.contains('\n');
            if let Some(c) = self.store.add_clip(if short { "tx-title" } else { "tx-caption" }, Some("T1"), None) {
                let content: String = trimmed.chars().take(280).collect();
                self.store.update_text(&c.id, |t| t.content = content);
                let name = if short { trimmed.to_string() } else { "Pasted text".into() };
                self.store.update_clip(&c.id, |k| k.name = name);
                self.store.toast("Added text from the clipboard");
            }
            return;
        }
        // 5. Nothing usable on the system clipboard: fall back to the last copied clip.
        self.store.paste(None, None);
    }

    // ---------- Import ----------
    pub fn pick_files(&mut self, place: Option<(f64, Option<String>)>, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: true, multiple: true, prompt: Some("Import".into()) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| this.import(paths, place, cx));
            }
        })
        .detach();
    }

    /// Add files to the media pool. With `place`, each file also lands on the timeline once it
    /// has been read: the first at the given time, the rest one after another.
    pub fn import(&mut self, paths: Vec<PathBuf>, place: Option<(f64, Option<String>)>, cx: &mut Context<Self>) {
        let paths = self.expand_folders(paths);
        let mut accepted = vec![];
        for p in paths {
            // A .cube file dropped in grades the selected picture clip.
            if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("cube")).unwrap_or(false) {
                match self.store.selected_clip().filter(|c| c.visual() && c.kind != AssetType::Text).map(|c| c.id.clone()) {
                    Some(id) => self.apply_lut(&id, None, &p),
                    None => self.store.toast("Select a picture clip, then drop the LUT on Liemo to grade it"),
                }
                continue;
            }
            // Subtitle files become captions on Titles.
            if crate::model::captions::is_subtitle_file(&p) {
                self.import_subtitles(&p);
                continue;
            }
            if import::kind_of(&p).is_none() {
                self.store.toast(format!("{} isn't a video, audio or image file", file_name(&p)));
                continue;
            }
            accepted.push(p);
        }
        if accepted.is_empty() {
            cx.notify();
            return;
        }
        let n = accepted.len();
        let where_ = if place.is_some() { "the timeline" } else { "the media pool" };
        self.store.toast(if n == 1 { format!("Adding 1 file to {where_}") } else { format!("Adding {n} files to {where_}") });
        let cursor = Rc::new(RefCell::new(place.as_ref().map(|p| p.0).unwrap_or(0.0)));
        // Read files one after another so they land on the timeline in order.
        let jobs: Vec<(PathBuf, String)> = accepted.into_iter().map(|p| (p, new_media_id())).collect();
        cx.spawn(async move |this, cx| {
            for (path, id) in jobs {
                let task = cx.background_spawn(async move { import::read_file(&path, id) });
                let res = task.await;
                let cursor = cursor.clone();
                let place = place.clone();
                let ok = this.update(cx, move |this, cx| {
                    match res {
                        Ok(imp) => {
                            let rec = imp.record.clone();
                            if let Some(t) = &imp.thumb {
                                let _ = storage::save_jpeg(t, &storage::media_thumb_path(&rec.id));
                            }
                            let _ = storage::put_media(&rec);
                            import::register_media(&rec, imp.thumb, imp.bitmap);
                            if !this.store.pool.contains(&rec.id) {
                                this.store.pool.push(rec.id.clone());
                                this.store.changed();
                            }
                            if let Some((_, track)) = &place {
                                let at = *cursor.borrow();
                                if let Some(c) = this.store.add_clip(&rec.id, track.as_deref(), Some(at)) {
                                    *cursor.borrow_mut() = c.start + c.dur;
                                }
                            }
                            // Big videos get an editing proxy straight away (unless turned off).
                            if rec.kind == AssetType::Video && crate::media::proxy::worth_it(rec.width, rec.height) && crate::ui::prefs::get("auto_proxy").and_then(|v| v.as_bool()).unwrap_or(true) {
                                this.make_proxy(&rec.id, cx);
                            }
                            if rec.kind != AssetType::Photo {
                                Self::load_payload_bg(rec, cx);
                            }
                            this.media_rev += 1;
                        }
                        Err(e) => this.store.toast(e.to_string()),
                    }
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    // ---------- Saving ----------
    /// The project as it is now, including edits not yet saved.
    pub fn record(&self) -> ProjectRecord {
        let s = &self.store;
        let mut r = self.project.clone();
        r.take(s);
        r.name = if s.name.trim().is_empty() { "Untitled project".into() } else { s.name.trim().to_string() };
        r.updated_at = storage::now_ms();
        r
    }
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save_state = SaveState::Saving;
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let _ = this.update(cx, |this, cx| this.save_now(cx));
        }));
    }
    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        let record = self.record();
        let rev = self.store.rev;
        self.project = record.clone();
        let env = self.env();
        let task = cx.background_spawn(async move {
            crate::model::time::set_env(env);
            let mut pool = crate::render::frames::DecoderPool::new(640, 640);
            let thumb = crate::render::thumbs::stage_snapshot(&record.clips, &record.tracks, &mut pool, 384);
            let r = storage::put_project(&record);
            match thumb {
                Some(t) => {
                    let _ = storage::save_jpeg(&t, &storage::project_thumb_path(&record.id));
                }
                None => {
                    let _ = std::fs::remove_file(storage::project_thumb_path(&record.id));
                }
            }
            images::forget(&format!("project:{}", record.id));
            (r.is_ok(), record.updated_at)
        });
        self.save_task = Some(cx.spawn(async move |this, cx| {
            let (ok, at) = task.await;
            let _ = this.update(cx, |this, cx| {
                if ok {
                    this.saved_rev = this.saved_rev.max(rev);
                    this.saved_at = at;
                    this.save_state = if this.saved_rev == this.store.rev { SaveState::Saved } else { SaveState::Saving };
                } else {
                    this.save_state = SaveState::Error;
                }
                cx.notify();
            });
        }));
    }
    /// Save straight away, without a thumbnail refresh (leaving the editor, quitting).
    pub fn save_now_blocking(&mut self) {
        if self.saved_rev == self.store.rev && self.save_state == SaveState::Saved {
            return;
        }
        let record = self.record();
        if storage::put_project(&record).is_ok() {
            self.saved_rev = self.store.rev;
            self.save_state = SaveState::Saved;
        }
    }

    // ---------- Zoom ----------
    /// Keep the time under the cursor (or the centre of the view) still while zooming.
    pub fn zoom_by(&mut self, f: f64, anchor_x: Option<f32>) {
        let view = self.geo.borrow().get("tl-view").copied();
        let view_w = view.map(|b| f32::from(b.size.width)).unwrap_or(800.0);
        let ax = anchor_x.unwrap_or(view_w / 2.0);
        let old = self.store.zoom;
        let t = (self.scroll_x + ax) as f64 / old;
        self.store.set_zoom(old * f);
        self.scroll_x = ((t * self.store.zoom) as f32 - ax).max(0.0);
    }
    pub fn zoom_to(&mut self, z: f64) {
        let f = z / self.store.zoom;
        self.zoom_by(f, None);
    }

    // ---------- Geometry ----------
    pub fn bounds(&self, key: &str) -> Option<Bounds<Pixels>> {
        self.geo.borrow().get(key).copied()
    }
    /// An invisible element that records its bounds under `key` each frame. Layout that's sized
    /// from these (the stage) is a frame behind, so a change asks for one more frame straight away
    /// rather than waiting for the next mouse move.
    pub fn track_bounds(&self, key: impl Into<String>) -> impl IntoElement {
        let geo = self.geo.clone();
        let key = key.into();
        canvas(move |b, window, _| {
            let old = geo.borrow_mut().insert(key, b);
            if old.is_some_and(|o| o != b) {
                window.refresh();
            }
        }, |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
    /// Timeline time under a window x position.
    pub fn time_at(&self, x: Pixels) -> f64 {
        let Some(v) = self.bounds("tl-view") else { return 0.0 };
        (((f32::from(x) - f32::from(v.origin.x)) + self.scroll_x) as f64 / self.store.zoom).max(0.0)
    }
    /// A window point → canvas units (1280×720) on the stage.
    pub fn stage_point(&self, p: Point<Pixels>) -> Option<(f32, f32)> {
        let b = self.bounds("stage")?;
        let w = f32::from(b.size.width).max(1.0);
        let h = f32::from(b.size.height).max(1.0);
        Some(((f32::from(p.x) - f32::from(b.origin.x)) / w * W(), (f32::from(p.y) - f32::from(b.origin.y)) / h * H()))
    }
    fn lane_at(&self, p: Point<Pixels>) -> Option<String> {
        let view = self.bounds("tl-lanes-view")?;
        if !view.contains(&p) {
            return None;
        }
        let geo = self.geo.borrow();
        if let Some(t) = self.store.tracks.iter().find(|t| geo.get(&format!("lane:{}", t.id)).map(|b| b.contains(&p)).unwrap_or(false)) {
            return Some(t.id.clone());
        }
        // Between rows or on a thin gap: pick the nearest lane by vertical centre so vertical
        // track targeting doesn't drop the move back onto the original track.
        let y = f32::from(p.y);
        let mut best: Option<(f32, String)> = None;
        for t in &self.store.tracks {
            let Some(b) = geo.get(&format!("lane:{}", t.id)) else { continue };
            let cy = f32::from(b.origin.y) + f32::from(b.size.height) / 2.0;
            let d = (cy - y).abs();
            if best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                best = Some((d, t.id.clone()));
            }
        }
        best.map(|(_, id)| id)
    }

    // ---------- Pointer drags ----------
    pub fn begin_drag(&mut self, d: Drag, cx: &mut Context<Self>) {
        self.drag = Some(d);
        cx.notify();
    }
    pub fn begin_slider(&mut self, key: String, min: f64, max: f64, step: f64, history: bool, apply: Apply, pos: Point<Pixels>, cx: &mut Context<Self>) {
        if history {
            self.store.begin_edit();
        }
        self.drag = Some(Drag::Slider { key, min, max, step, apply, history });
        self.drag_move(pos, Modifiers::default(), cx);
    }

    fn drag_move(&mut self, pos: Point<Pixels>, mods: Modifiers, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        let mut drag = drag;
        match &mut drag {
            Drag::Slider { key, min, max, step, apply, .. } => {
                if let Some(b) = self.bounds(key) {
                    let f = ((f32::from(pos.x) - f32::from(b.origin.x)) / f32::from(b.size.width).max(1.0)).clamp(0.0, 1.0) as f64;
                    let mut v = *min + (*max - *min) * f;
                    if *step > 0.0 {
                        v = (((v - *min) / *step).round() * *step + *min).clamp(*min, *max);
                    }
                    let apply = apply.clone();
                    apply(self, v);
                }
            }
            Drag::Scrub { .. } => {
                let t = snap_frame(self.time_at(pos.x));
                self.seek(t);
            }
            Drag::Clip(d) => self.clip_drag_move(d, pos, mods),
            Drag::Wheel { key, clip, uid, which } => {
                let (k, c, u, w) = (key.clone(), clip.clone(), uid.clone(), *which);
                self.wheel_drag(&k, &c, &u, w, pos);
            }
            Drag::Marquee { x0, y0, additive, base, moved } => {
                let (x, y) = (f32::from(pos.x), f32::from(pos.y));
                if !*moved && (x - *x0).hypot(y - *y0) < 3.0 {
                    self.drag = Some(drag);
                    return;
                }
                *moved = true;
                let r = Bounds::from_corners(gpui::point(px(x.min(*x0)), px(y.min(*y0))), gpui::point(px(x.max(*x0)), px(y.max(*y0))));
                let geo = self.geo.borrow();
                let mut ids: Vec<String> = if *additive { base.clone() } else { vec![] };
                let mut hit: Vec<(f64, String)> = self
                    .store
                    .clips
                    .iter()
                    .filter(|c| geo.get(&format!("clip:{}", c.id)).map(|b| b.intersects(&r)).unwrap_or(false))
                    .filter(|c| !self.store.track(&c.track).locked)
                    .map(|c| (c.start, c.id.clone()))
                    .collect();
                drop(geo);
                hit.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (_, id) in hit {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                self.store.select_many(ids);
                self.marquee = Some(r);
            }
            Drag::Resize { edge, start, size0 } => self.resize_drag(*edge, *start, *size0, pos),
            Drag::StageMove { id, o, b0, start, begun } => {
                if let Some(p) = self.stage_point(pos) {
                    self.stage_move(id, *o, *b0, *start, begun, p, mods);
                }
            }
            Drag::StageScale { id, s0, center, start, begun } => {
                if let Some(p) = self.stage_point(pos) {
                    self.stage_scale(id, *s0, *center, *start, begun, p);
                }
            }
            Drag::StageRotate { id, r0, center, start, begun } => {
                if let Some(p) = self.stage_point(pos) {
                    self.stage_rotate(id, *r0, *center, *start, begun, p, mods);
                }
            }
            Drag::StageCrop { id, edge, start_crop, start, lock_aspect, begun } => {
                if let Some(p) = self.stage_point(pos) {
                    self.stage_crop(id, *edge, start_crop, *start, *lock_aspect, begun, p, mods);
                }
            }
            Drag::Range { thumb } => {
                if let Some(b) = self.bounds("ex-range") {
                    let f = ((f32::from(pos.x) - f32::from(b.origin.x)) / f32::from(b.size.width).max(1.0)).clamp(0.0, 1.0) as f64;
                    let dur = self.store.end().max(1.0 / FPS());
                    let v = (f * dur * FPS()).round() / FPS();
                    if let Some(e) = &mut self.export {
                        e.custom[*thumb] = v;
                    }
                }
            }
        }
        self.drag = Some(drag);
        cx.notify();
    }

    pub(super) fn drag_end(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        match drag {
            Drag::Slider { history, .. } => {
                if history {
                    self.store.end_edit();
                }
            }
            Drag::Scrub { was_playing } => {
                if was_playing {
                    self.play();
                }
            }
            Drag::Clip(d) => {
                self.snap_at = None;
                self.dragging_clip = None;
                self.readout = None;
                if d.moved && matches!(d.mode, ClipMode::Trim(_)) {
                    // Trim edits never overlap anything, so nothing needs settling.
                    self.store.changed();
                    self.restart_audio();
                } else if d.moved {
                    if d.group.is_empty() {
                        // Keep the drop time. Layer mode puts overlapping picture clips on
                        // full-frame lanes without cutting either one.
                        self.store.settle(&d.id, false);
                    } else {
                        let mut ids: Vec<String> = d.group.iter().map(|(i, _)| i.clone()).collect();
                        ids.push(d.id.clone());
                        self.store.settle_many(&ids);
                    }
                    self.restart_audio();
                } else if !d.group.is_empty() {
                    // A click (no drag) on one of several selected clips selects just that one.
                    self.store.select(Some(d.id.clone()));
                }
            }
            Drag::Marquee { x0, additive, moved, .. } => {
                self.marquee = None;
                if !moved {
                    // A plain click on empty timeline: clear the selection and move the playhead there.
                    if !additive {
                        self.store.select(None);
                    }
                    let t = snap_frame(self.time_at(px(x0)));
                    self.seek(t);
                }
            }
            Drag::StageMove { begun, .. } | Drag::StageScale { begun, .. } | Drag::StageRotate { begun, .. } | Drag::StageCrop { begun, .. } => {
                if begun {
                    self.store.end_edit();
                }
                self.stage_guides.clear();
                self.readout = None;
            }
            Drag::Range { .. } => {}
            Drag::Wheel { .. } => self.store.end_edit(),
            Drag::Resize { .. } => self.layout.save(),
        }
        cx.notify();
    }

    fn clip_drag_move(&mut self, d: &mut ClipDrag, pos: Point<Pixels>, mods: Modifiers) {
        let (x, y) = (f32::from(pos.x), f32::from(pos.y));
        if !d.moved && (x - d.x0).hypot(y - d.y0) < 3.0 {
            return;
        }
        if !d.moved {
            self.store.commit();
            d.moved = true;
            self.dragging_clip = Some(d.id.clone());
        }
        if let ClipMode::Trim(op) = d.mode {
            return self.trim_drag_move(d, op, x);
        }
        let id = d.id.clone();
        let (o_start, o_dur, o_in) = (d.o_start, d.o_dur, d.o_in);
        let Some(cur) = self.store.clip(&id).cloned() else { return };
        let zoom = self.store.zoom;
        // ⌥ held during a drag: free placement (same idea as temporarily turning Snap off).
        let snap = self.store.snap && !mods.alt;
        let pts = &d.pts;
        let snap_to = |t: f64| -> (f64, Option<f64>) {
            if !snap {
                return (t, None);
            }
            // ~6px of pull — tight enough for precise stills/overlays without fighting the drag.
            let tol = 6.0 / zoom;
            let mut best: Option<f64> = None;
            for &p in pts {
                if (p - t).abs() < tol && best.map(|b| (p - t).abs() < (b - t).abs()).unwrap_or(true) {
                    best = Some(p);
                }
            }
            match best {
                Some(b) => (b, Some(b)),
                None => (t, None),
            }
        };
        let dx = (x - d.x0) as f64 / zoom;
        let media = matches!(cur.kind, AssetType::Video | AssetType::Audio);
        let a = asset(&cur.asset);
        let mut hit = None;
        let mut start = cur.start;
        let mut dur = cur.dur;
        let mut in_ = cur.in_;
        let mut track = cur.track.clone();
        match d.mode {
            ClipMode::Move => {
                // A group can't go before 0 either.
                let lowest = d.group.iter().map(|(_, s)| *s).fold(o_start, f64::min);
                let mut ns = (o_start + dx).max(o_start - lowest);
                let a1 = snap_to(ns);
                let a2 = snap_to(ns + cur.dur);
                if a1.1.is_some() {
                    ns = a1.0;
                    hit = a1.1;
                } else if a2.1.is_some() {
                    ns = a2.0 - cur.dur;
                    hit = a2.1;
                }
                start = snap_frame(ns.max(o_start - lowest).max(0.0));
                if d.group.is_empty() {
                    if let Some(tid) = self.lane_at(pos) {
                        if tid != cur.track && accepts(&self.store.tracks, &tid, cur.kind) && !self.store.track(&tid).locked {
                            track = tid;
                        }
                    }
                }
                let delta = start - o_start;
                for (gid, gs) in &d.group {
                    let ns = snap_frame((gs + delta).max(0.0));
                    self.store.update_clip(gid, |c| c.start = ns);
                }
            }
            ClipMode::Left => {
                let end = o_start + o_dur;
                let sn = snap_to(o_start + dx);
                hit = sn.1;
                let mut ns = sn.0.min(end - min_clip()).max(0.0);
                if self.store.edit_mode == crate::model::store::EditMode::Insert {
                    // Insert mode never cuts: the start edge stops at the previous clip.
                    let prev_end = self
                        .store
                        .clips
                        .iter()
                        .filter(|k| k.track == cur.track && k.id != id && k.start + k.dur <= o_start + 1e-6)
                        .fold(0.0f64, |m, k| m.max(k.start + k.dur));
                    ns = ns.max(prev_end);
                }
                if media && !cur.ramped() {
                    ns = ns.max(o_start - o_in / cur.speed());
                }
                start = snap_frame(ns);
                dur = end - start;
                in_ = if cur.ramped() {
                    // Along a ramp, the footage skipped is the ramp's integral.
                    let cut = start - cur.start;
                    if cut >= 0.0 { cur.in_ + cur.src_offset(cut) } else { cur.in_ + cut * cur.value("speed", 0.0).unwrap_or(1.0) }
                } else if cur.frozen() {
                    o_in
                } else {
                    o_in + (start - o_start) * cur.speed()
                }
                .max(0.0);
            }
            ClipMode::Right => {
                let sn = snap_to(o_start + o_dur + dx);
                hit = sn.1;
                let mut d = (sn.0 - cur.start).max(min_clip());
                if media && !cur.frozen() {
                    if let Some(a) = &a {
                        if !cur.ramped() {
                            d = d.min((a.dur - cur.in_) / cur.speed());
                        }
                    }
                }
                dur = snap_frame(d);
            }
            ClipMode::Trim(_) => return,
            ClipMode::Stretch => {
                let sn = snap_to(o_start + o_dur + dx);
                self.snap_at = sn.1;
                self.store.stretch_to(&id, o_dur, d.o_speed, (sn.0 - o_start).max(min_clip()));
                let sp = self.store.clip(&id).map(|c| c.speed()).unwrap_or(1.0);
                self.readout = Some(format!("{:.2}×", sp));
                return;
            }
        }
        let shift = start - cur.start;
        self.store.update_clip(&id, |c| {
            c.start = start;
            c.dur = dur;
            c.in_ = in_;
            c.track = track;
            c.fade_in = c.fade_in.min(dur / 2.0);
            c.fade_out = c.fade_out.min(dur / 2.0);
            if d.mode == ClipMode::Left && shift != 0.0 {
                // Keys stay on the same moment of the footage.
                crate::model::keys::shift(&mut c.keys, shift);
            }
        });
        self.snap_at = hit;
    }

    /// A Trim tool drag: work the edit out afresh from the timeline as it was, so it never drifts.
    fn trim_drag_move(&mut self, d: &mut ClipDrag, op: crate::model::trim::TrimOp, x: f32) {
        use crate::model::trim::{trim, TrimOp};
        let zoom = self.store.zoom;
        let mut dx = (x - d.x0) as f64 / zoom;
        // The edge being dragged snaps to cuts, the playhead and markers.
        let (o_end, o_start) = (d.o_start + d.o_dur, d.o_start);
        let edges: Vec<f64> = match op {
            TrimOp::RippleTail | TrimOp::Roll { tail: true } => vec![o_end],
            TrimOp::RippleHead | TrimOp::Roll { tail: false } => vec![o_start],
            TrimOp::Slide => vec![o_start, o_end],
            TrimOp::Slip => vec![],
        };
        self.snap_at = None;
        if self.store.snap {
            let tol = 8.0 / zoom;
            let best = edges.iter().flat_map(|e| d.pts.iter().map(move |p| (p - (e + dx), *p))).filter(|(gap, _)| gap.abs() < tol).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
            if let Some((gap, p)) = best {
                dx += gap;
                self.snap_at = Some(p);
            }
        }
        let dx = snap_frame(dx.abs()) * dx.signum();
        match trim(&d.base, &d.id, op, dx, min_clip()) {
            Ok((clips, done)) => {
                self.store.clips = clips;
                self.store.rev += 1;
                let what = match op {
                    TrimOp::RippleHead | TrimOp::RippleTail => "Ripple",
                    TrimOp::Roll { .. } => "Roll",
                    TrimOp::Slip => "Slip",
                    TrimOp::Slide => "Slide",
                };
                self.readout = Some(format!("{what} {}{}", if done >= 0.0 { "+" } else { "−" }, tc(done.abs())));
            }
            Err(e) => self.readout = Some(e.to_string()),
        }
    }

    /// Switch the timeline tool.
    pub fn set_tool(&mut self, t: Tool) {
        if self.tool != t {
            self.tool = t;
            self.store.toast(match t {
                Tool::Select => "Select: move and trim clips  A",
                Tool::Trim => "Trim: drag an edge to ripple, ⌥ on a cut to roll; drag a clip to slip, ⌥ to slide  T",
                Tool::Blade => "Blade: click a clip to cut it there  B",
            });
        }
    }

    /// Set properties of a clip as it is at the playhead: keyed ones get a key there.
    pub fn set_props_now(&mut self, id: &str, props: &[(&str, f64)]) {
        let Some(start) = self.store.clip(id).map(|c| c.start) else { return };
        let lt = self.store.time - start;
        for (p, v) in props {
            self.store.set_prop(id, p, *v, lt);
        }
    }
    /// Preview zoom, 1 (fit) to 8, keeping the point under `anchor` (stage-wrap coordinates) still.
    pub fn set_preview_zoom(&mut self, z: f32, anchor: Option<(f32, f32)>) {
        let z = z.clamp(1.0, 8.0);
        let old = self.pv_zoom;
        if let (Some((ax, ay)), Some(b)) = (anchor, self.bounds("stage-wrap")) {
            // The anchor's offset from the wrap's centre, scaled with the zoom.
            let (cx, cy) = (ax - f32::from(b.size.width) / 2.0, ay - f32::from(b.size.height) / 2.0);
            let k = z / old;
            self.pv_pan = (cx - (cx - self.pv_pan.0) * k, cy - (cy - self.pv_pan.1) * k);
        } else {
            let k = z / old;
            self.pv_pan = (self.pv_pan.0 * k, self.pv_pan.1 * k);
        }
        self.pv_zoom = z;
        if z <= 1.0 {
            self.pv_pan = (0.0, 0.0);
        }
    }
    /// The preview alone, full screen; again (or Esc) to come back.
    pub fn toggle_cinema(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cinema = !self.cinema;
        if self.cinema {
            self.cinema_went_fullscreen = !window.is_fullscreen();
            if self.cinema_went_fullscreen {
                window.toggle_fullscreen();
            }
        } else if self.cinema_went_fullscreen && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        cx.notify();
    }
    /// Start renaming a track or marker in place.
    pub fn start_rename(&mut self, what: Rename, window: &mut Window, cx: &mut Context<Self>) {
        let name = match &what {
            Rename::Track(id) => self.store.track(id).name.clone(),
            Rename::Marker(i) => self.store.markers.get(*i).map(|m| m.name.clone()).unwrap_or_default(),
        };
        self.renaming = Some(what);
        self.rename_input.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }
    fn finish_rename(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(what) = self.renaming.take() else { return };
        if keep {
            let v = self.rename_input.read(cx).value().trim().to_string();
            match what {
                Rename::Track(id) => self.store.rename_track(&id, &v),
                Rename::Marker(i) => self.store.update_marker(i, |m| m.name = v),
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
    /// The keyframe button for a property: a key at the playhead, or none.
    pub fn toggle_key_now(&mut self, id: &str, prop: &str) {
        let Some(start) = self.store.clip(id).map(|c| c.start) else { return };
        let lt = self.store.time - start;
        self.store.toggle_key(id, prop, lt);
    }
    /// Every clip as it stands at the playhead (keyframes applied), for hit-testing the picture.
    pub fn posed_clips(&self) -> Vec<Clip> {
        let t = self.store.time;
        self.store.clips.iter().map(|c| c.posed(t)).collect()
    }
    /// The clip with its keyed properties as they are at the playhead.
    pub fn posed(&self, id: &str) -> Option<Clip> {
        self.store.clip(id).map(|c| c.posed(self.store.time))
    }

    // Stage gestures (move with snapping to centre lines and safe margins; scale from a corner;
    // rotate about the box centre). Coordinates are canvas units.
    #[allow(clippy::too_many_arguments)]
    fn stage_move(&mut self, id: &str, o: (f64, f64), b0: BoxR, start: (f32, f32), begun: &mut bool, p: (f32, f32), mods: Modifiers) {
        let k = self.bounds("stage").map(|b| f32::from(b.size.width) / W()).unwrap_or(1.0);
        if !*begun {
            if ((p.0 - start.0) * k).hypot((p.1 - start.1) * k) < 2.0 {
                return;
            }
            *begun = true;
            self.store.begin_edit();
        }
        let mut nx = o.0 + (p.0 - start.0) as f64;
        let mut ny = o.1 + (p.1 - start.1) as f64;
        let mut found = vec![];
        if self.store.snap && !mods.alt {
            const SAFE: f32 = 0.05;
            let tol = 7.0 / k;
            let cx = b0.cx + (nx - o.0) as f32;
            let cy = b0.cy + (ny - o.1) as f32;
            let (hw, hh) = (b0.w / 2.0, b0.h / 2.0);
            let rotated = (b0.rot % 90.0).abs() > 0.5;
            let mut xs = vec![(W() / 2.0, cx)];
            let mut ys = vec![(H() / 2.0, cy)];
            if !rotated {
                xs.push((W() * SAFE, cx - hw));
                xs.push((W() * (1.0 - SAFE), cx + hw));
                ys.push((H() * SAFE, cy - hh));
                ys.push((H() * (1.0 - SAFE), cy + hh));
            }
            if let Some((t, c)) = xs.iter().find(|(t, c)| (t - c).abs() < tol) {
                nx += (t - c) as f64;
                found.push((true, *t));
            }
            if let Some((t, c)) = ys.iter().find(|(t, c)| (t - c).abs() < tol) {
                ny += (t - c) as f64;
                found.push((false, *t));
            }
        }
        let (nx, ny) = (nx.round(), ny.round());
        self.set_props_now(id, &[("x", nx), ("y", ny)]);
        self.stage_guides = found;
        self.readout = Some(format!("X {nx}  Y {ny}"));
    }
    fn stage_scale(&mut self, id: &str, s0: f64, center: (f32, f32), start: (f32, f32), begun: &mut bool, p: (f32, f32)) {
        if !*begun {
            *begun = true;
            self.store.begin_edit();
        }
        let Some(clip) = self.posed(id) else { return };
        let d0 = (start.0 - center.0).hypot(start.1 - center.1).max(1.0) as f64;
        let s = ((s0 * (p.0 - center.0).hypot(p.1 - center.1) as f64) / d0).clamp(0.05, 8.0);
        // Keep the box centre where it is: compensate the offset for the scale change.
        let r = local_rect(&clip);
        let lc = ((r.x + r.w / 2.0 - W() / 2.0) as f64, (r.y + r.h / 2.0 - H() / 2.0) as f64);
        let a = clip.rot.to_radians();
        let ds = s - clip.scale;
        let shift = ((lc.0 * a.cos() - lc.1 * a.sin()) * ds, (lc.0 * a.sin() + lc.1 * a.cos()) * ds);
        let s = (s * 1000.0).round() / 1000.0;
        self.set_props_now(id, &[("scale", s), ("x", (clip.x - shift.0).round()), ("y", (clip.y - shift.1).round())]);
        self.readout = Some(format!("{}%", (s * 100.0).round()));
    }
    #[allow(clippy::too_many_arguments)]
    fn stage_rotate(&mut self, id: &str, r0: f64, center: (f32, f32), start: (f32, f32), begun: &mut bool, p: (f32, f32), mods: Modifiers) {
        if !*begun {
            *begun = true;
            self.store.begin_edit();
        }
        let Some(clip) = self.posed(id) else { return };
        let a0 = (start.1 - center.1).atan2(start.0 - center.0);
        let a1 = (p.1 - center.1).atan2(p.0 - center.0);
        let mut r = r0 + ((a1 - a0) as f64).to_degrees();
        r = (((r + 180.0) % 360.0) + 360.0) % 360.0 - 180.0;
        if mods.shift {
            r = (r / 15.0).round() * 15.0;
        }
        r = r.round();
        // Rotation pivots on the canvas centre; move the clip so it turns about its own box.
        let rect = local_rect(&clip);
        let lc = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let before = to_canvas(&clip, lc.0, lc.1);
        let after = to_canvas(&Clip { rot: r, ..clip.clone() }, lc.0, lc.1);
        self.set_props_now(id, &[("rot", r), ("x", (clip.x + (before.0 - after.0) as f64).round()), ("y", (clip.y + (before.1 - after.1) as f64).round())]);
        self.readout = Some(format!("{r}°"));
    }

    /// Drag a source-crop edge/corner. Pointer is in canvas units; crop is fractions of W×H local frame.
    #[allow(clippy::too_many_arguments)]
    fn stage_crop(
        &mut self,
        id: &str,
        edge: CropEdge,
        start_crop: &Crop,
        start: (f32, f32),
        lock_aspect: bool,
        begun: &mut bool,
        p: (f32, f32),
        mods: Modifiers,
    ) {
        let Some(clip) = self.store.clip(id).cloned() else { return };
        if !clip.croppable() {
            return;
        }
        if clip.rot.abs() > 0.5 {
            self.store.toast("Reset rotation to crop");
            self.image_tool = ImageTool::Select;
            return;
        }
        if !*begun {
            *begun = true;
            self.store.begin_edit();
        }
        // Work in the clip's local space so transform doesn't skew the fractions.
        let (lx0, ly0) = geometry::to_local(&clip, start.0, start.1);
        let (lx1, ly1) = geometry::to_local(&clip, p.0, p.1);
        let pb = crate::render::compositor::picture_box(&clip);
        let dx = ((lx1 - lx0) / pb.w.max(1.0)) as f64;
        let dy = ((ly1 - ly0) / pb.h.max(1.0)) as f64;
        let mut c = start_crop.clone();
        let aspect = {
            let kw = (1.0 - start_crop.left - start_crop.right).max(0.05);
            let kh = (1.0 - start_crop.top - start_crop.bottom).max(0.05);
            kw / kh
        };
        let lock = lock_aspect || mods.shift;
        match edge {
            CropEdge::Left => c.left = start_crop.left + dx,
            CropEdge::Right => c.right = start_crop.right - dx,
            CropEdge::Top => c.top = start_crop.top + dy,
            CropEdge::Bottom => c.bottom = start_crop.bottom - dy,
            CropEdge::Nw => {
                c.left = start_crop.left + dx;
                c.top = start_crop.top + dy;
            }
            CropEdge::Ne => {
                c.right = start_crop.right - dx;
                c.top = start_crop.top + dy;
            }
            CropEdge::Se => {
                c.right = start_crop.right - dx;
                c.bottom = start_crop.bottom - dy;
            }
            CropEdge::Sw => {
                c.left = start_crop.left + dx;
                c.bottom = start_crop.bottom - dy;
            }
        }
        if lock && matches!(edge, CropEdge::Nw | CropEdge::Ne | CropEdge::Se | CropEdge::Sw) {
            let kw = (1.0 - c.left - c.right).max(0.05);
            let want_h = kw / aspect;
            let mid_y = (c.top + (1.0 - c.bottom)) / 2.0;
            c.top = (mid_y - want_h / 2.0).max(0.0);
            c.bottom = (1.0 - (mid_y + want_h / 2.0)).max(0.0);
        }
        let c = c.clamped();
        self.store.update_clip(id, |k| k.crop = (!c.is_identity()).then_some(c.clone()));
        self.readout = Some(format!(
            "Crop L {:.0}% · R {:.0}% · T {:.0}% · B {:.0}%",
            c.left * 100.0,
            c.right * 100.0,
            c.top * 100.0,
            c.bottom * 100.0
        ));
    }

    pub fn start_stage_crop(&mut self, edge: CropEdge, pos: Point<Pixels>, mods: Modifiers, cx: &mut Context<Self>) {
        let Some(c) = self.store.selected_clip().cloned() else { return };
        if !c.croppable() {
            self.store.toast("Crop works on photos, video and stills");
            return;
        }
        if c.rot.abs() > 0.5 {
            self.store.toast("Reset rotation to crop");
            return;
        }
        let Some(p) = self.stage_point(pos) else { return };
        self.begin_drag(
            Drag::StageCrop {
                id: c.id.clone(),
                edge,
                start_crop: c.crop.clone().unwrap_or_default(),
                start: p,
                lock_aspect: mods.shift,
                begun: false,
            },
            cx,
        );
    }

    /// Freeze frame from the toolbar or ⇧F: the selected clip, or else the top picture clip
    /// under the playhead, holds that frame for 2 seconds and then plays on.
    pub fn freeze_at_playhead(&mut self) {
        let t = self.store.time;
        let sel = self.store.selected_clip().filter(|c| c.start - 1e-6 <= t && t <= c.start + c.dur + 1e-6).map(|c| c.id.clone());
        let id = sel.or_else(|| {
            self.store
                .clips
                .iter()
                .filter(|c| c.visual() && !matches!(c.kind, AssetType::Text | AssetType::Overlay) && c.start <= t && t < c.start + c.dur)
                .max_by_key(|c| self.store.tracks.iter().position(|tr| tr.id == c.track).map(|i| usize::MAX - i).unwrap_or(0))
                .map(|c| c.id.clone())
        });
        match id {
            Some(id) => {
                self.store.freeze_frame(&id, 2.0);
                self.restart_audio();
            }
            None => self.store.toast("Put the playhead over a video clip to freeze it"),
        }
    }

    pub fn set_page(&mut self, page: EditorPage, window: &mut Window, cx: &mut Context<Self>) {
        if page == EditorPage::Export {
            if !self.store.clips.is_empty() {
                self.open_export(window, cx);
            }
            return;
        }
        if self.page == page {
            return;
        }
        self.page = page;
        prefs::set("editorPage", serde_json::Value::String(page.id().into()));
        if page != EditorPage::Image {
            self.image_tool = ImageTool::Select;
        }
        // Leaving Image restores Edit panel visibility from the saved layout blob (already in self.layout).
        cx.notify();
    }

    /// Panel visibility for the current page. Edit uses saved prefs; others are ephemeral.
    pub fn panels_now(&self) -> (bool, bool, bool) {
        if let Some(&p) = self.page_panels.get(&self.page) {
            return p;
        }
        self.page_default_panels()
    }

    /// What each page shows until its panels are toggled.
    fn page_default_panels(&self) -> (bool, bool, bool) {
        match self.page {
            EditorPage::Edit => (self.layout.lib, self.layout.insp, self.layout.tl),
            EditorPage::Image => (false, true, false),
            EditorPage::Assemble => (true, false, true),
            EditorPage::Look => (false, true, self.layout.tl),
            EditorPage::Sound => (false, true, true),
            EditorPage::Export => (self.layout.lib, self.layout.insp, self.layout.tl),
        }
    }

    pub fn set_image_tool(&mut self, tool: ImageTool, cx: &mut Context<Self>) {
        match tool {
            ImageTool::Crop => {
                let ok = self.store.selected_clip().map(|c| c.croppable() && c.rot.abs() <= 0.5).unwrap_or(false);
                if !ok {
                    if self.store.selected_clip().map(|c| c.rot.abs() > 0.5).unwrap_or(false) {
                        self.store.toast("Reset rotation to crop");
                    } else {
                        self.store.toast("Select a photo, video or still to crop");
                    }
                    return;
                }
            }
            ImageTool::Cutout => {
                let Some(c) = self.store.selected_clip().cloned() else {
                    self.store.toast("Select a picture clip first");
                    return;
                };
                if !c.visual() || c.kind == AssetType::Text {
                    self.store.toast("Cutout works on picture clips");
                    return;
                }
                // Apply remove-bg if missing, then enter pick mode.
                self.store.commit();
                let uid = if let Some(fx) = c.effects.iter().find(|e| e.id == "remove-bg") {
                    fx.uid.clone()
                } else if let Some(fx) = crate::fx::registry::make_clip_effect("remove-bg", 1.0) {
                    let uid = fx.uid.clone();
                    self.store.update_clip(&c.id, |k| k.effects.insert(0, fx));
                    uid
                } else {
                    self.store.toast("Remove background isn't available");
                    return;
                };
                self.pick_fx = Some((c.id.clone(), uid));
                self.store.toast("Click the object to keep on the picture");
            }
            ImageTool::Round => {
                let Some(c) = self.store.selected_clip().cloned() else {
                    self.store.toast("Select a picture clip first");
                    return;
                };
                if !c.visual() {
                    return;
                }
                self.apply_corner_preset(&c.id, "round");
            }
            ImageTool::Select => {}
        }
        self.image_tool = tool;
        cx.notify();
    }

    pub fn start_clip_drag(&mut self, id: &str, mode: ClipMode, pos: Point<Pixels>, mods: Modifiers, cx: &mut Context<Self>) {
        // Shift- or ⌘-click adds a clip to the selection or takes it out.
        if mode == ClipMode::Move && (mods.shift || mods.platform) {
            self.store.toggle_select(id);
            cx.notify();
            return;
        }
        let in_group = self.store.is_selected(id) && self.store.many_selected();
        if in_group {
            self.store.focus_in_selection(id);
        } else {
            self.store.select(Some(id.to_string()));
        }
        let Some(c) = self.store.clip(id).cloned() else { return };
        if self.store.track(&c.track).locked {
            let n = self.store.track(&c.track).name.clone();
            self.store.toast(format!("{n} is locked"));
            cx.notify();
            return;
        }
        // Blade: cut the clip where it was clicked (on the playhead when that's close by).
        if self.tool == Tool::Blade {
            let mut t = snap_frame(self.time_at(pos.x));
            if self.store.snap && ((t - self.store.time) * self.store.zoom).abs() < 8.0 {
                t = self.store.time;
            }
            let keep = self.store.time;
            self.store.select(Some(id.to_string()));
            self.store.time = t;
            self.store.split();
            self.store.time = keep;
            self.restart_audio();
            cx.notify();
            return;
        }
        let mut mode = mode;
        if self.tool == Tool::Trim {
            use crate::model::trim::{trim, TrimOp};
            let op = match (mode, mods.alt) {
                (ClipMode::Left, false) => TrimOp::RippleHead,
                (ClipMode::Right, false) => TrimOp::RippleTail,
                (ClipMode::Left, true) => TrimOp::Roll { tail: false },
                (ClipMode::Right, true) => TrimOp::Roll { tail: true },
                (_, false) => TrimOp::Slip,
                (_, true) => TrimOp::Slide,
            };
            // Tell straight away when the edit can't happen (no footage to slip, no cut to roll).
            if let Err(e) = trim(&self.store.clips, id, op, 0.0, min_clip()) {
                self.store.toast(e);
                cx.notify();
                return;
            }
            mode = ClipMode::Trim(op);
        }
        // Trimming works on one clip; moving takes the whole selection along.
        let group: Vec<(String, f64)> = if in_group && mode == ClipMode::Move {
            self.store.selected_clips().iter().filter(|k| k.id != id && !self.store.track(&k.track).locked).map(|k| (k.id.clone(), k.start)).collect()
        } else {
            vec![]
        };
        if mode == ClipMode::Right && mods.alt {
            if c.ramped() || c.frozen() || matches!(c.kind, AssetType::Text | AssetType::Image | AssetType::Photo | AssetType::Music) {
                self.store.toast(if c.ramped() { "This clip has a speed ramp. Change it with the Speed keyframes." } else { "Rate stretch changes the speed of video and audio clips" });
            } else {
                mode = ClipMode::Stretch;
            }
        }
        let mut pts = vec![0.0, self.store.time];
        // Beat magnets help cutting audio to the groove; for picture/overlay Move they make
        // precise placement feel sticky, so only include them when dragging sound or trimming.
        let want_beats = matches!(mode, ClipMode::Trim(_)) || c.kind.is_audio();
        for k in self.store.clips.iter().filter(|k| k.id != id && !group.iter().any(|(g, _)| *g == k.id)) {
            pts.push(k.start);
            pts.push(k.start + k.dur);
            if want_beats && k.kind.is_audio() {
                pts.extend(self.beat_times(k));
            }
        }
        pts.extend(self.store.markers.iter().map(|m| m.t));
        pts.extend([self.store.in_out.0, self.store.in_out.1].into_iter().flatten());
        self.begin_drag(
            Drag::Clip(ClipDrag { id: id.to_string(), mode, x0: f32::from(pos.x), y0: f32::from(pos.y), o_start: c.start, o_dur: c.dur, o_in: c.in_, o_speed: c.speed(), group, pts, moved: false, base: if matches!(mode, ClipMode::Trim(_)) { self.store.clips.clone() } else { vec![] } }),
            cx,
        );
    }

    /// A press on empty timeline: a click moves the playhead, a drag draws a selection box.
    pub fn start_marquee(&mut self, ev: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        let additive = ev.modifiers.shift || ev.modifiers.platform;
        let base = if additive { self.store.selection() } else { vec![] };
        self.begin_drag(Drag::Marquee { x0: f32::from(ev.position.x), y0: f32::from(ev.position.y), additive, base, moved: false }, cx);
    }

    pub fn start_stage_gesture(&mut self, kind: &str, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(c) = self.store.selected_clip().map(|c| c.posed(self.store.time)) else { return };
        if self.locked_on_stage(&c) {
            cx.notify();
            return;
        }
        let Some(p) = self.stage_point(pos) else { return };
        let b = clip_box(&c);
        let d = match kind {
            "scale" => Drag::StageScale { id: c.id.clone(), s0: c.scale, center: (b.cx, b.cy), start: p, begun: false },
            "rotate" => Drag::StageRotate { id: c.id.clone(), r0: c.rot, center: (b.cx, b.cy), start: p, begun: false },
            _ => Drag::StageMove { id: c.id.clone(), o: (c.x, c.y), b0: b, start: p, begun: false },
        };
        self.begin_drag(d, cx);
    }
    pub fn locked_on_stage(&mut self, c: &Clip) -> bool {
        let t = self.store.track(&c.track).clone();
        if t.locked {
            self.store.toast(format!("{} is locked. Unlock it to move things on it.", t.name));
        }
        t.locked
    }

    // ---------- Library drag and file drops ----------
    fn update_drop_target(&mut self, pos: Point<Pixels>, payload: Option<&DragPayload>) {
        let target = (|| {
            let kind = payload.map(|p| p.kind).unwrap_or(PayloadKind::Asset);
            if kind != PayloadKind::Asset {
                // Effects and transitions go onto a clip.
                let view = self.bounds("tl-lanes-view")?;
                if !view.contains(&pos) {
                    return None;
                }
                let geo = self.geo.borrow();
                return self.store.clips.iter().find(|c| geo.get(&format!("clip:{}", c.id)).map(|b| b.contains(&pos)).unwrap_or(false)).map(|c| DropTarget::Clip(c.id.clone()));
            }
            if let Some(track) = self.lane_at(pos) {
                let mut time = snap_frame(self.time_at(pos.x));
                // Overlay tracks layer what's dropped on them (see stack_target), so the drop
                // lands right where it's let go.
                let layers = self.store.track(&track).kind == crate::model::types::TrackKind::Overlay
                    || self.store.track(&track).kind == crate::model::types::TrackKind::Video
                        && self.store.edit_mode == crate::model::store::EditMode::Layer;
                if self.store.edit_mode == crate::model::store::EditMode::Insert && !layers {
                    // Same rule as the drop itself: inside a clip lands before it (first half) or after it.
                    if let Some(h) = self.store.clips.iter().find(|k| k.track == track && time > k.start && time < k.start + k.dur) {
                        time = if time - h.start < h.dur / 2.0 { h.start } else { h.start + h.dur };
                    }
                }
                let ok = match payload {
                    Some(p) => asset(&p.id).map(|a| accepts(&self.store.tracks, &track, a.kind)).unwrap_or(false),
                    None => true,
                } && !self.store.track(&track).locked;
                return Some(DropTarget::Lane { track, time, ok });
            }
            if self.bounds("stage-wrap").map(|b| b.contains(&pos)).unwrap_or(false) {
                return Some(DropTarget::Stage);
            }
            if payload.is_none() {
                return Some(DropTarget::Pool);
            }
            None
        })();
        self.drop_target = target;
    }

    fn drop_payload(&mut self, p: &DragPayload, cx: &mut Context<Self>) {
        let target = self.drop_target.take();
        self.lib_drag = None;
        let Some(t) = target else { return };
        match (&t, p.kind) {
            (DropTarget::Clip(id), PayloadKind::Effect) => self.store.apply_effect(&p.id, Some(id)),
            (DropTarget::Clip(id), PayloadKind::Transition) => self.store.apply_transition(&p.id, Some(id)),
            (DropTarget::Stage, PayloadKind::Asset) => {
                self.store.add_clip(&p.id, None, None);
            }
            (DropTarget::Lane { track, time, ok }, PayloadKind::Asset) => {
                let tr = self.store.track(track).clone();
                if tr.locked {
                    self.store.toast(format!("{} is locked. Unlock it to drop clips there.", tr.name));
                    return;
                }
                let kind = asset(&p.id).map(|a| a.kind).unwrap_or(AssetType::Scene);
                if !ok {
                    let def = self.store.track(default_track(kind)).name.clone();
                    self.store.toast(format!("{} doesn't take {} clips, so it went on {def}.", tr.name, format!("{kind:?}").to_lowercase()));
                }
                self.store.add_clip(&p.id, if *ok { Some(track.as_str()) } else { None }, Some(*time));
            }
            _ => {}
        }
        cx.notify();
    }

    fn drop_files(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let target = self.drop_target.take();
        let files: Vec<PathBuf> = paths.paths().to_vec();
        match target {
            Some(DropTarget::Lane { track, time, .. }) => {
                if self.store.track(&track).locked {
                    let n = self.store.track(&track).name.clone();
                    self.store.toast(format!("{n} is locked. Unlock it to drop clips there."));
                    cx.notify();
                    return;
                }
                self.import(files, Some((time, Some(track))), cx);
            }
            Some(DropTarget::Stage) => {
                let t = self.store.time;
                self.import(files, Some((t, None)), cx);
            }
            _ => self.import(files, None, cx),
        }
    }

    pub fn add_at_playhead(&mut self, id: &str) {
        if let Some(c) = self.store.add_clip(id, None, None) {
            self.store.toast(format!("Added {} at {}", c.name, tc(c.start)));
        }
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick(window);
        // Text-field bounds are re-recorded every frame; drop ones whose field has gone.
        self.geo.borrow_mut().retain(|k, _| !k.starts_with("input:"));

        // Changes to the edit: autosave, sound and picture follow.
        if self.store.rev != self.scheduled_rev {
            self.scheduled_rev = self.store.rev;
            self.schedule_save(cx);
        }
        let rev_changed = self.store.rev != self.arc_rev;
        if rev_changed {
            self.sync_audio_timeline();
        }
        let media_changed = self.media_rev != self.seen_media_rev;
        self.seen_media_rev = self.media_rev;
        let key = (self.store.time, self.store.rev, media_changed);
        // Render at the stage's real device pixels so Fit is sharp in a normal window too
        // (fullscreen only looked sharp before because the stage got more CSS pixels).
        // stage_size already includes pv_zoom for layout; unwrap it so we don't square the zoom.
        let dpr = window.scale_factor().max(1.0);
        let fit_w = if self.pv_zoom > 1.01 { self.stage_size.0 / self.pv_zoom } else { self.stage_size.0 };
        let fit = if fit_w > 1.0 { fit_w * dpr / W() } else { dpr };
        let scale = (fit * self.pv_zoom.max(1.0)).clamp(1.0, 4.0);
        // Prefer slightly more pixels over slightly fewer (round-down made windowed Fit soft).
        let scale = (scale * 4.0).ceil() / 4.0;
        if self.last_job.map(|k| k.0 != key.0 || k.1 != key.1).unwrap_or(true) || media_changed || scale != self.last_scale || self.reset_media {
            self.refresh_arcs();
            let reset_media = std::mem::take(&mut self.reset_media);
            self.previewer.request(Job { time: self.store.time, clips: self.clips_arc.clone(), tracks: self.tracks_arc.clone(), reset_media, env: self.env(), scale });
            self.last_job = Some(key);
            self.last_scale = scale;
        }

        // Toasts from edit actions.
        if !self.store.toasts.is_empty() {
            let msgs: Vec<String> = self.store.toasts.drain(..).collect();
            cx.defer_in(window, move |_, window, cx| {
                for m in msgs {
                    window.push_notification(SharedString::from(m), cx);
                }
            });
        }

        // Keep the clip's text box in step with the selection (and with undo).
        let sel_text = self.store.selected_clip().and_then(|c| c.text.as_ref().map(|t| (c.id.clone(), t.content.clone())));
        match sel_text {
            Some((id, content)) => {
                let cur = self.text_input.read(cx).value().to_string();
                if self.text_bound.as_deref() != Some(&id) || (!self.text_focused && cur != content) {
                    self.text_bound = Some(id);
                    self.text_input.update(cx, |s, cx| s.set_value(content, window, cx));
                }
            }
            None => self.text_bound = None,
        }
        let name_now = self.name_input.read(cx).value().to_string();
        if name_now != self.store.name && !self.name_input.read(cx).focus_handle(cx).is_focused(window) {
            let n = self.store.name.clone();
            self.name_input.update(cx, |s, cx| s.set_value(n, window, cx));
        }

        let entity = cx.entity();
        let dragging = self.drag.is_some();
        div()
            .id("editor")
            .key_context("Editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                // Clicking away from a text field gives the keyboard back to the editor. A click in
                // a text field (which has just focused it) or anywhere else (an open menu) keeps focus.
                let in_field = this.geo.borrow().iter().any(|(k, b)| k.starts_with("input:") && b.contains(&ev.position));
                if !in_field && this.text_entry_focused(window, cx) {
                    window.focus(&this.focus, cx);
                }
            }))
            .on_drag_move::<DragPayload>(cx.listener(|this, ev: &gpui::DragMoveEvent<DragPayload>, _, cx| {
                let p = ev.drag(cx).clone();
                this.lib_drag = Some(p.clone());
                let before = this.drop_target.clone();
                this.update_drop_target(ev.event.position, Some(&p));
                if before != this.drop_target {
                    cx.notify();
                }
            }))
            .on_drop::<DragPayload>(cx.listener(|this, p: &DragPayload, _, cx| this.drop_payload(p, cx)))
            .on_drag_move::<ExternalPaths>(cx.listener(|this, ev: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                let before = this.drop_target.clone();
                this.update_drop_target(ev.event.position, None);
                if before != this.drop_target {
                    cx.notify();
                }
            }))
            .on_drop::<ExternalPaths>(cx.listener(|this, p: &ExternalPaths, _, cx| this.drop_files(p, cx)))
            .size_full()
            .bg(canvas_bg())
            .text_color(ink())
            .font_family(SANS)
            .text_size(px(14.))
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .pb_3()
            .when(self.cinema, |d| d.p_0().child(div().flex().flex_1().min_h_0().child(self.render_preview(window, cx))))
            .when(!self.cinema, |d| d.child(self.render_top_bar(window, cx)))
            .when(!self.cinema, |d| d.child(
                // Everything under the top bar: the editor, and the AI sidebar beside it, full height.
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .when({ let (lib, _, _) = self.panels_now(); lib }, |d| d.child(self.render_library(window, cx)).child(self.splitter(layout::Edge::Library, cx)))
                                    .child(div().flex().flex_1().min_w(px(280.)).min_h_0().child(self.render_preview(window, cx)))
                                    .when({ let (_, insp, _) = self.panels_now(); insp }, |d| d.child(self.splitter(layout::Edge::Inspector, cx)).child(self.render_inspector(window, cx))),
                            )
                            .when({ let (_, _, tl) = self.panels_now(); tl }, |d| {
                                let tl_h = if self.page == EditorPage::Assemble { self.layout.tl_h.max(400.) } else { self.layout.tl_h };
                                d.child(self.splitter(layout::Edge::Timeline, cx))
                                    .child(div().h(px(tl_h)).flex_none().flex().flex_col().child(self.render_timeline(window, cx)))
                            }),
                    )
                    .when(self.agent.open, |d| d.child(self.splitter(layout::Edge::Agent, cx)).child(self.render_agent(cx))),
            ))
            .when(!self.cinema, |d| d.child(self.render_page_switcher(window, cx)))
            .when(self.palette.open && self.export.is_none(), |d| d.child(self.render_palette(window, cx)))
            .when(self.brand_edit.is_some(), |d| d.child(self.render_brand(cx)))
            .when(self.check.is_some(), |d| d.child(self.render_check(cx)))
            .when(self.stock.is_some(), |d| d.child(self.render_stock(cx)))
            .when(self.connect_edit.is_some(), |d| d.child(self.render_connect(cx)))
            .when_some(self.export.is_some().then_some(()), |d, _| d.child(self.render_export(window, cx)))
            .when(dragging, |d| {
                // While a pointer drag runs, follow the pointer anywhere in the window.
                let e1 = entity.clone();
                let e2 = entity.clone();
                d.child(
                    canvas(|_, _, _| {}, move |_, _, window, _| {
                        let e1 = e1.clone();
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _w, cx| {
                            if phase == DispatchPhase::Bubble {
                                // A release can land before this listener exists (a quick click
                                // ends before the next frame). Moving with no button held means
                                // the drag is over, so end it instead of following the pointer.
                                if ev.pressed_button.is_none() {
                                    e1.update(cx, |this, cx| this.drag_end(cx));
                                } else {
                                    e1.update(cx, |this, cx| this.drag_move(ev.position, ev.modifiers, cx));
                                }
                            }
                        });
                        let e2 = e2.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _w, cx| {
                            if phase == DispatchPhase::Bubble {
                                e2.update(cx, |this, cx| this.drag_end(cx));
                            }
                        });
                    })
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            })
    }
}
