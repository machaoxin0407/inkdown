#![cfg_attr(windows, windows_subsystem = "windows")]
use anyhow::{Context as _, Result, anyhow, ensure};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, ThemeMode, TitleBar,
    input::{Editor, EditorState, Input, InputEvent, InputState},
};
use inkdown_core::{
    files,
    library::{Item, Library, Plan},
    links,
    profile::{Draft, Mode, Position, Profile, Session, Theme as ModeTheme},
    search, workspace,
};
use inkdown_markdown::{
    Article, Block, Kind,
    wire::{Graphic, GraphicKind},
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

mod actions;
mod chrome;
mod data;
mod diagnostics;
mod documents;
mod pacing;
mod panels;
mod reader;
mod shell;
mod typeset;
use chrome::*;
use data::*;
use documents::*;
use panels::*;
use typeset::*;

const WELCOME: &str = include_str!("welcome.md");
const LARGE: usize = 5 * 1024 * 1024;
type Cx<'a> = gpui::Context<'a, Desk>;

fn run() -> Result<()> {
    let args: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.is_file() && files::markdown(p) || p.is_dir())
        .filter_map(|p| {
            fs::canonicalize(p)
                .ok()
                .map(|p| inkdown_core::clean_path(&p))
        })
        .collect();
    let root = inkdown_core::data_path();
    let Some(profile) = Profile::acquire(&root, &args)? else {
        return Ok(());
    };
    let session = profile.session();
    let mut initial_error = None;
    let settings = session.unwrap_or_else(|e| {
        initial_error = Some(e.to_string());
        Session::default()
    });
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            gpui_component::set_locale("zh-CN");
            let bounds = Bounds::centered(
                None,
                size(px(settings.window_size[0]), px(settings.window_size[1])),
                cx,
            );
            let plan = diagnostics::Scenario::from_env(&profile.root);
            let focus = plan.as_ref().is_none_or(|test| test.kind == "ime");
            let mut options = WindowOptions {
                window_bounds: Some(if settings.maximized {
                    WindowBounds::Maximized(bounds)
                } else {
                    WindowBounds::Windowed(bounds)
                }),
                window_min_size: Some(size(px(760.), px(520.))),
                focus,
                ..TitleBar::window_options()
            };
            // Benchmark a foreground render budget without taking focus from the user's window.
            if plan.as_ref().is_some_and(|v| v.kind == "benchmark") {
                options.inactive_frame_interval = None;
            }
            let open = cx.open_window(options, move |window, cx| {
                let view = cx
                    .new(|cx| Desk::new(profile, settings, args, initial_error, plan, window, cx));
                let weak = view.downgrade();
                window.on_window_should_close(cx, move |w, cx| {
                    weak.update(cx, |desk, cx| desk.request_quit(w, cx))
                        .unwrap_or(true)
                });
                cx.new(|cx| Root::new(view, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(e) = open.await {
                    report_error(&format!("创建窗口失败 {e:#}"));
                    cx.update(|cx| cx.quit());
                } else if focus {
                    cx.update(|cx| cx.activate(true));
                }
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
        });
    Ok(())
}
fn report_error(msg: &str) {
    let _ = fs::write(inkdown_core::data_path().join("startup-error.txt"), msg);
    if std::env::var_os("INKDOWN_NATIVE_SCENARIO").is_none() {
        rfd::MessageDialog::new()
            .set_title("墨页 Inkdown")
            .set_description(msg)
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}
fn main() {
    std::panic::set_hook(Box::new(|panic| {
        let data = inkdown_core::data_path();
        let _ = fs::create_dir_all(&data);
        let _ = fs::write(
            data.join("panic.log"),
            format!("{panic}\n{}", std::backtrace::Backtrace::force_capture()),
        );
    }));
    if let Err(e) = run() {
        report_error(&format!("{e:#}"));
        std::process::exit(1);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Books,
    Files,
    Outline,
    Recent,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Split,
    Sidebar,
}
struct Desk {
    profile: Profile,
    settings: Session,
    focus: FocusHandle,
    split_focus: FocusHandle,
    rail_focus: FocusHandle,
    dark: bool,
    docs: Vec<Tab>,
    active: usize,
    side: Side,
    compact: bool,
    drawer: bool,
    drag: Option<Drag>,
    main_left: f32,
    data: Data,
    graphics: Graphics,
    layer: Option<Layer>,
    field: Entity<InputState>,
    sidebar_field: Entity<InputState>,
    find_field: Entity<InputState>,
    find: Option<Find>,
    sidebar_query: String,
    hit_list: Vec<search::Hit>,
    query_due: Option<Instant>,
    query_version: Arc<AtomicU64>,
    msg: Option<(String, Instant)>,
    error: Option<String>,
    page_scroll: ListState,
    scroll_clock: pacing::ScrollClock,
    back: Vec<Visit>,
    next: Vec<Visit>,
    session_dirty: bool,
    last_session: Instant,
    last_external: Instant,
    last_ipc: Instant,
    pending_watch: Option<Instant>,
    active_task: Option<String>,
    closing: bool,
    header_title: String,
    scenario: Option<diagnostics::Scenario>,
    _subscriptions: Vec<Subscription>,
}
impl Desk {
    fn new(
        profile: Profile,
        settings: Session,
        args: Vec<PathBuf>,
        initial_error: Option<String>,
        scenario: Option<diagnostics::Scenario>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let field = cx.new(|cx| InputState::new(w, cx));
        let sidebar_field = cx.new(|cx| InputState::new(w, cx).placeholder("搜索标题或正文"));
        let find_field = cx.new(|cx| InputState::new(w, cx).placeholder("在当前文档中查找"));
        let subscriptions = vec![
            cx.subscribe_in(&field, w, |s, _, event: &InputEvent, w, cx| match event {
                InputEvent::PressEnter { .. } => s.act(Cmd::Submit, w, cx),
                InputEvent::Change => {
                    if let Some(Layer::Picker(p)) = &mut s.layer {
                        p.cursor = 0;
                        p.scroll.scroll_to_top_of_item(0);
                    }
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(
                &sidebar_field,
                w,
                |s, input, event: &InputEvent, w, cx| match event {
                    InputEvent::Change if !input.read(cx).is_composing() => {
                        s.sidebar_query = input.read(cx).value().to_string();
                        s.queue_search();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        if let Some(h) = s.hit_list.first() {
                            s.act(Cmd::Hit(h.clone()), w, cx);
                        }
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &find_field,
                w,
                |s, input, event: &InputEvent, w, cx| match event {
                    InputEvent::Change if !input.read(cx).is_composing() => s.update_find(w, cx),
                    InputEvent::PressEnter { shift, .. } => {
                        s.act(Cmd::NextMatch(if *shift { -1 } else { 1 }), w, cx)
                    }
                    _ => {}
                },
            ),
        ];
        let side = if settings.show_library {
            Side::Books
        } else {
            Side::Files
        };
        let compact = f32::from(w.viewport_size().width) <= 920.;
        let now = Instant::now();
        let mut s = Self {
            profile,
            settings,
            focus,
            split_focus: cx.focus_handle(),
            rail_focus: cx.focus_handle(),
            dark: false,
            docs: vec![],
            active: 0,
            side,
            compact,
            drawer: false,
            drag: None,
            main_left: 0.,
            data: Data::default(),
            graphics: Graphics::default(),
            layer: None,
            field,
            sidebar_field,
            find_field,
            find: None,
            sidebar_query: String::new(),
            hit_list: vec![],
            query_due: None,
            query_version: Arc::new(AtomicU64::new(0)),
            msg: None,
            error: initial_error,
            page_scroll: ListState::new(0, ListAlignment::Top, px(300.)),
            scroll_clock: Default::default(),
            back: vec![],
            next: vec![],
            session_dirty: true,
            last_session: now,
            last_external: now,
            last_ipc: now,
            pending_watch: None,
            active_task: None,
            closing: false,
            header_title: String::new(),
            scenario,
            _subscriptions: subscriptions,
        };
        if s.scenario
            .as_ref()
            .is_some_and(|t| matches!(t.kind.as_str(), "layout" | "events"))
        {
            s.settings.theme = ModeTheme::Light;
        }
        s.apply_theme(w, cx);
        s.startup(args, w, cx);
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(70))
                    .await;
                if weak.update_in(cx, |s, w, cx| s.pulse(w, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        s
    }
    fn apply_theme(&mut self, w: &mut Window, cx: &mut Cx) {
        self.dark = match self.settings.theme {
            ModeTheme::Dark => true,
            ModeTheme::Light => false,
            ModeTheme::System => matches!(
                w.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        gpui_component::Theme::change(
            if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(w),
            cx,
        );
        gpui_component::Theme::update(cx, |t| {
            t.font_size = px(13.);
            t.font_family = "Microsoft YaHei UI".into();
            t.mono_font_family = "Cascadia Mono".into();
            t.mono_font_size = px(14.);
        });
        self.graphics.clear();
        self.session_dirty = true;
    }
    fn fail(&mut self, e: impl std::fmt::Display, cx: &mut Cx) {
        self.error = Some(e.to_string());
        cx.notify();
    }
    fn notify(&mut self, msg: impl Into<String>, cx: &mut Cx) {
        self.msg = Some((msg.into(), Instant::now()));
        cx.notify();
    }
    fn side_visible(&self) -> bool {
        if self.compact {
            self.drawer
        } else {
            self.settings.sidebar
        }
    }
    fn pulse(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(mut scenario) = self.scenario.take() {
            scenario.tick(self, w, cx);
            self.scenario = Some(scenario)
        }
        if self.closing {
            return;
        }
        self.scroll_clock.expire();
        if self
            .msg
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(3))
        {
            self.msg = None;
            cx.notify();
        }
        if self.settings.theme == ModeTheme::System
            && self.dark
                != matches!(
                    w.appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                )
        {
            self.apply_theme(w, cx);
            cx.notify();
        }
        if self.layer.is_none()
            && self.active_task.is_none()
            && self.last_ipc.elapsed() > Duration::from_millis(450)
        {
            self.last_ipc = Instant::now();
            if let Ok(Some(paths)) = self.profile.messages() {
                if self.scenario.is_none() {
                    w.activate_window();
                }
                for p in paths {
                    let path = PathBuf::from(p);
                    self.act(
                        if path.is_dir() {
                            Cmd::Workspace(path)
                        } else {
                            Cmd::Open(path)
                        },
                        w,
                        cx,
                    );
                }
            }
        }
        self.poll_docs(w, cx);
        self.poll_data(w, cx);
        self.poll_graphics(w, cx);
        if self.session_dirty && self.last_session.elapsed() > Duration::from_millis(1250) {
            if let Err(e) = self.persist(w, cx) {
                self.fail(e, cx);
            }
            self.last_session = Instant::now();
            self.session_dirty = false;
        }
    }
    fn modal_input(&mut self, text: &str, placeholder: &str, w: &mut Window, cx: &mut Cx) {
        self.field.update(cx, |field, cx| {
            field.set_placeholder(placeholder.to_owned(), w, cx);
            field.set_value(text.to_owned(), w, cx);
            field.focus(w, cx);
            field.select_all(w, cx);
        });
        cx.notify()
    }
}
