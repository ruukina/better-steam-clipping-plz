//! libmpv 재생기를 egui의 OpenGL 화면에 연결한다.

use std::ffi::{CStr, CString, c_void};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::glow::{self, HasContext};
use eframe::{egui, egui_glow};
use libmpv2::events::{Event, PropertyData};
use libmpv2::render::{
    OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType, mpv_render_update,
};
use libmpv2::{Format, Mpv};

use crate::playlist::{self, PlaylistDir};
use crate::steam_markers::{self, SteamMarker};
use crate::timeline::Timeline;

type ProcLoader = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

struct Target {
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: (i32, i32),
}

struct Renderer {
    context: Option<RenderContext<'static>>,
    target: Option<Target>,
}

// 렌더 컨텍스트는 egui의 paint callback과 on_exit에서만 쓰며, 둘 다 UI 스레드에서 실행된다.
unsafe impl Send for Renderer {}

/// 작업 스레드가 갱신하고 UI 스레드가 읽는 재생 상태.
#[derive(Default, Clone)]
struct State {
    loaded: bool,
    failed: bool,
    paused: bool,
    at_end: bool,
    position: f64,
    restarts: u64,
}

enum Request {
    /// 영상의 `session.mpd`.
    Open(PathBuf),
    Seek(f64),
    /// 이 시각에 있는 키프레임으로 빠르게 탐색한다.
    SeekKeyframe(f64),
    Pause(bool),
    /// 영상을 닫고 화면을 비운다.
    Close,
    /// 이 시각에 닿으면 영상의 끝처럼 멈춘다. `None`이면 끝까지 재생한다.
    StopAt(Option<f64>),
    Quit,
}

pub struct Player {
    requests: Sender<Request>,
    worker: Option<JoinHandle<()>>,
    state: Arc<Mutex<State>>,
    renderer: Arc<Mutex<Renderer>>,
    new_frames: Arc<AtomicU64>,
    view: State,
    timeline: Option<Arc<Timeline>>,
    steam_markers: Arc<[SteamMarker]>,
    incoming: Receiver<io::Result<(Timeline, Vec<SteamMarker>)>>,
    /// 열 수 없거나, 열어 둔 사이에 파일이 없어졌는지.
    unreadable: bool,
    /// 닫거나 재생할 수 없던 영상의 화면이 드러나지 않게 가리고 있는지.
    /// 다음 영상의 첫 화면이 나올 때 걷는다.
    hidden: bool,
    /// 열려 있는 영상. 닫거나 다른 영상을 열면 해제되어, 파일을 지켜보던 스레드가 끝난다.
    opened: Option<Arc<()>>,
    range: Option<Range>,
    in_flight: Option<InFlight>,
    queued: Option<f64>,
}

/// 구간 재생의 상태.
struct Range {
    /// 마지막으로 보여줄 프레임.
    end_frame: usize,
    /// 시작 위치로 탐색을 마치고 재생을 시작했는지.
    started: bool,
}

/// `frame`은 보여주고 다음 프레임은 보여주지 않는 시각.
fn stop_time(timeline: &Timeline, frame: usize) -> f64 {
    (timeline.time(frame) + timeline.end_time(frame)) / 2.0
}

struct InFlight {
    target: f64,
    /// 키프레임 탐색으로 가고 있는지.
    keyframe: bool,
    frames_before: u64,
    restarts_before: u64,
    restarted_at: Option<Instant>,
}

/// 키프레임 탐색에서 뒤로 더하는 시간(초).
///
/// 재생목록에 적은 조각의 길이와 실제 길이가 조금씩 다르고, 소리가 화면보다 최대 약 0.18초
/// 늦게 시작하는 영상도 있다. 키프레임의 시각을 그대로 쓰면 바로 앞 조각의 키프레임으로 갈 수 있다.
/// 이 차이보다 크고 키프레임 간격보다 훨씬 작다.
const KEYFRAME_MARGIN: f64 = 0.5;

/// 열어 둔 영상의 파일이 남아 있는지 확인하는 간격.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

const TIME_POS: u64 = 1;
const PAUSE: u64 = 2;
const EOF_REACHED: u64 = 3;

/// mpv 코어의 응답을 기다리는 호출은 모두 이 스레드에서 한다.
/// 렌더링하는 UI 스레드가 코어를 기다리면 서로 멈춘다(mpv/render.h의 "Threading").
fn run_worker(
    mpv: &'static Mpv,
    requests: Receiver<Request>,
    state: Arc<Mutex<State>>,
    playlists: PlaylistDir,
    repaint: egui::Context,
) {
    // 재생을 끝까지 할 때 멈추는 시각. Steam에서 자른 클립은 파일의 끝보다 앞이다.
    let mut file_end = "none".to_owned();
    loop {
        for request in requests.try_iter() {
            let result = match request {
                Request::Open(path) => {
                    *state.lock().unwrap() = State::default();
                    let cut = playlist::steam_cut(&path).ok().flatten();
                    let limit = |time: Option<f64>| {
                        time.map_or_else(|| "none".to_owned(), |time| format!("{time:.6}"))
                    };
                    let start = limit(cut.as_ref().map(|cut| cut.start));
                    file_end = limit(cut.as_ref().map(|cut| cut.end));
                    match playlists.write(&path) {
                        Ok(playlist) => mpv
                            .set_property("start", &*start)
                            .and_then(|()| mpv.set_property("end", &*file_end))
                            .and_then(|()| mpv.command("loadfile", &[&playlist.to_string_lossy()]))
                            .and_then(|()| mpv.set_property("pause", false)),
                        Err(error) => {
                            eprintln!("{}: {error}", path.display());
                            state.lock().unwrap().failed = true;
                            repaint.request_repaint();
                            mpv.command("stop", &[])
                        }
                    }
                }
                Request::Seek(target) => {
                    mpv.command("seek", &[&format!("{target:.6}"), "absolute+exact"])
                }
                Request::SeekKeyframe(target) => {
                    let target = format!("{:.6}", target + KEYFRAME_MARGIN);
                    mpv.command("seek", &[&target, "absolute+keyframes"])
                }
                Request::Pause(paused) => mpv.set_property("pause", paused),
                Request::Close => {
                    state.lock().unwrap().loaded = false;
                    mpv.command("stop", &[])
                }
                Request::StopAt(Some(time)) => mpv.set_property("end", &*format!("{time:.6}")),
                Request::StopAt(None) => mpv.set_property("end", &*file_end),
                Request::Quit => return,
            };
            if let Err(error) = result {
                eprintln!("mpv: {error}");
            }
        }

        let Some(event) = mpv.wait_event(0.002) else {
            continue;
        };
        match event {
            Ok(Event::FileLoaded) => {
                state.lock().unwrap().loaded = true;
            }
            Ok(Event::PlaybackRestart) => {
                let position = mpv.get_property("time-pos").unwrap_or(0.0);
                let at_end = mpv.get_property("eof-reached").unwrap_or(false);
                let mut state = state.lock().unwrap();
                state.position = position;
                state.at_end = at_end;
                state.restarts += 1;
            }
            Ok(Event::PropertyChange {
                change,
                reply_userdata,
                ..
            }) => {
                let mut state = state.lock().unwrap();
                match (reply_userdata, change) {
                    (TIME_POS, PropertyData::Double(position)) => state.position = position,
                    (PAUSE, PropertyData::Flag(paused)) => state.paused = paused,
                    (EOF_REACHED, PropertyData::Flag(at_end)) => state.at_end = at_end,
                    _ => {}
                }
            }
            Err(error) => {
                eprintln!("mpv: {error}");
                let mut state = state.lock().unwrap();
                state.failed = !state.loaded;
            }
            _ => continue,
        }
        repaint.request_repaint();
    }
}

impl Player {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mpv = Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            init.set_option("hwdec", "auto-safe")?;
            init.set_option("keep-open", "yes")?;
            init.set_option("keep-open-pause", false)?;
            // 영상과 소리의 시작 시각이 다를 때 위치가 밀리지 않도록 기록된 시각을 그대로 쓴다.
            init.set_option("rebase-start-time", false)?;
            init.set_option("video-timing-offset", "0")?;
            // 스크립트 기능 없이 빌드한 libmpv에는 이 옵션들이 없다.
            let _ = init.set_option("load-scripts", false);
            let _ = init.set_option("ytdl", false);
            Ok(())
        })
        .map_err(|e| format!("mpv init: {e}"))?;
        let mpv: &'static Mpv = Box::leak(Box::new(mpv));
        for (name, format, id) in [
            ("time-pos", Format::Double, TIME_POS),
            ("pause", Format::Flag, PAUSE),
            ("eof-reached", Format::Flag, EOF_REACHED),
        ] {
            mpv.observe_property(name, format, id)
                .map_err(|e| format!("observe {name}: {e}"))?;
        }

        let loader: ProcLoader = cc.get_proc_address.clone().ok_or("no OpenGL loader")?;
        let mut context = mpv
            .create_render_context(vec![
                RenderParam::ApiType(RenderParamApiType::OpenGl),
                RenderParam::InitParams(OpenGLInitParams {
                    get_proc_address: |loader: &ProcLoader, name| {
                        let name = CString::new(name).unwrap();
                        loader(&name) as *mut c_void
                    },
                    ctx: loader,
                }),
            ])
            .map_err(|e| format!("mpv render context: {e}"))?;
        let repaint = cc.egui_ctx.clone();
        context.set_update_callback(move || repaint.request_repaint());

        let state = Arc::new(Mutex::new(State::default()));
        let (requests, receiver) = channel();
        let worker = {
            let (state, repaint) = (state.clone(), cc.egui_ctx.clone());
            let playlists =
                PlaylistDir::create("play").map_err(|e| format!("temporary folder: {e}"))?;
            std::thread::spawn(move || run_worker(mpv, receiver, state, playlists, repaint))
        };

        Ok(Self {
            requests,
            worker: Some(worker),
            state,
            renderer: Arc::new(Mutex::new(Renderer {
                context: Some(context),
                target: None,
            })),
            new_frames: Arc::default(),
            view: State::default(),
            timeline: None,
            steam_markers: Arc::default(),
            incoming: channel().1,
            unreadable: false,
            hidden: true,
            opened: None,
            range: None,
            in_flight: None,
            queued: None,
        })
    }

    /// 영상을 닫고, 다음 영상을 열 때까지 검은 화면을 보여준다.
    pub fn close(&mut self) {
        self.reset();
        self.incoming = channel().1;
        self.pause();
        let _ = self.requests.send(Request::Close);
    }

    /// 앞서 연 영상의 상태를 잊는다.
    fn reset(&mut self) {
        self.in_flight = None;
        self.queued = None;
        self.range = None;
        self.timeline = None;
        self.unreadable = false;
        self.opened = None;
        self.view = State::default();
        *self.state.lock().unwrap() = State::default();
    }

    /// 영상을 열고 처음부터 재생한다. `steam`은 Steam이 설치된 폴더다.
    pub fn open(&mut self, manifest: &Path, steam: Option<PathBuf>, ctx: &egui::Context) {
        self.reset();
        let opened = Arc::default();
        let watching = Arc::downgrade(&opened);
        self.opened = Some(opened);
        let _ = self.requests.send(Request::Open(manifest.to_owned()));

        let (sender, receiver) = channel();
        self.incoming = receiver;
        let (manifest, ctx) = (manifest.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let send = |opened| {
                let _ = sender.send(opened);
                ctx.request_repaint();
            };
            let read = playlist::steam_cut(&manifest).and_then(|cut| {
                let (init, segments) = playlist::video_files(&manifest)?;
                let timeline = Timeline::read(&init, &segments, cut.as_ref())?;
                Ok((timeline, segments))
            });
            let segments = match read {
                Ok((timeline, segments)) => {
                    let markers = steam_markers::read(&manifest, &timeline, steam.as_deref());
                    send(Ok((timeline, markers)));
                    segments
                }
                Err(error) => return send(Err(error)),
            };
            // Steam은 백그라운드 녹화 영상을 앞에서부터 지우므로 첫 조각만 확인하면 된다.
            while watching.strong_count() > 0 {
                if !segments[0].is_file() {
                    return send(Err(io::ErrorKind::NotFound.into()));
                }
                std::thread::sleep(WATCH_INTERVAL);
            }
        });
    }

    /// 작업 스레드의 상태를 가져오고, 기다리던 다음 동작이 있으면 이어서 한다.
    pub fn poll(&mut self) {
        match self.incoming.try_recv() {
            Ok(Ok((timeline, markers))) => {
                self.timeline = Some(Arc::new(timeline));
                self.steam_markers = markers.into();
            }
            Ok(Err(error)) => {
                eprintln!("timeline: {error}");
                self.unreadable = true;
                self.timeline = None;
                self.range = None;
                self.in_flight = None;
                self.queued = None;
                self.pause();
                let _ = self.requests.send(Request::Close);
            }
            Err(_) => {}
        }
        self.view = self.state.lock().unwrap().clone();
        self.hidden =
            self.failed() || self.opened.is_none() || (self.hidden && self.view.restarts == 0);
        self.finish_seek();
        self.advance_range();
    }

    fn finish_seek(&mut self) {
        let Some(seek) = &mut self.in_flight else {
            return;
        };
        if self.view.restarts <= seek.restarts_before {
            return;
        }
        let restarted_at = *seek.restarted_at.get_or_insert_with(Instant::now);
        let drawn = self.new_frames.load(Ordering::Relaxed) > seek.frames_before;
        if !drawn && restarted_at.elapsed().as_millis() < 100 {
            return;
        }
        let (target, keyframe) = (seek.target, seek.keyframe);
        self.in_flight = None;
        if let Some(target) = self.queued.take() {
            self.start_seek(target);
        } else if keyframe && (self.view.position - target).abs() > 0.001 {
            // 가까이 있는 다른 키프레임에 멈췄다.
            self.send_seek(target, false);
        }
    }

    fn advance_range(&mut self) {
        if self.seeking() {
            return;
        }
        let (Some(range), Some(timeline)) = (&mut self.range, &self.timeline) else {
            return;
        };
        if !range.started {
            range.started = true;
            let stop = Request::StopAt(Some(stop_time(timeline, range.end_frame)));
            let _ = self.requests.send(stop);
            let _ = self.requests.send(Request::Pause(false));
        } else if self.view.at_end {
            let end = timeline.time(range.end_frame);
            let _ = self.requests.send(Request::Pause(true));
            self.seek(end);
        }
    }

    /// 정확한 프레임으로 탐색한다. 앞선 탐색이 끝나지 않았으면 가장 최근 위치만 기억해 둔다.
    ///
    /// 구간 재생 중이었다면 구간을 잊고, 재생하던 상태는 유지한다.
    pub fn seek(&mut self, target: f64) {
        if self.range.take().is_some_and(|range| range.started) {
            let _ = self.requests.send(Request::StopAt(None));
            self.start_seek(target);
        } else if let Some(seek) = &self.in_flight {
            self.queued = (seek.target != target).then_some(target);
        } else if (self.view.position - target).abs() > 0.001 {
            self.start_seek(target);
        }
    }

    fn start_seek(&mut self, target: f64) {
        let keyframe = self
            .timeline
            .as_ref()
            .is_some_and(|timeline| timeline.is_keyframe_at(target));
        self.send_seek(target, keyframe);
    }

    fn send_seek(&mut self, target: f64, keyframe: bool) {
        self.queued = None;
        self.in_flight = Some(InFlight {
            target,
            keyframe,
            frames_before: self.new_frames.load(Ordering::Relaxed),
            restarts_before: self.view.restarts,
            restarted_at: None,
        });
        let _ = self.requests.send(if keyframe {
            Request::SeekKeyframe(target)
        } else {
            Request::Seek(target)
        });
    }

    pub fn seeking(&self) -> bool {
        self.in_flight.is_some()
    }

    pub fn play(&mut self) {
        let _ = self.requests.send(Request::Pause(false));
    }

    pub fn pause(&mut self) {
        let _ = self.requests.send(Request::Pause(true));
    }

    /// `start`부터 `end`까지, 두 프레임을 모두 포함해 재생하고 `end`에서 멈춘다.
    pub fn play_range(&mut self, start: usize, end: usize) {
        let Some(timeline) = self.timeline.clone() else {
            return;
        };
        self.pause();
        self.seek(timeline.time(start));
        self.range = Some(Range {
            end_frame: end,
            started: false,
        });
    }

    /// 재생을 끊지 않고 이어 가다가 `end`에서 멈춘다. 재생 중일 때만 쓴다.
    pub fn play_on_until(&mut self, end: usize) {
        let Some(timeline) = &self.timeline else {
            return;
        };
        let stop = Request::StopAt(Some(stop_time(timeline, end)));
        let _ = self.requests.send(stop);
        self.range = Some(Range {
            end_frame: end,
            started: true,
        });
    }

    /// 재생하고 편집할 준비가 끝났을 때만 값이 있다.
    pub fn timeline(&self) -> Option<Arc<Timeline>> {
        self.timeline.clone().filter(|_| self.view.loaded)
    }

    /// 열려 있는 영상의 Steam 마커. `timeline`에 값이 있을 때만 맞다.
    pub fn steam_markers(&self) -> Arc<[SteamMarker]> {
        self.steam_markers.clone()
    }

    pub fn failed(&self) -> bool {
        self.view.failed || self.unreadable
    }

    pub fn playing(&self) -> bool {
        self.view.loaded && !self.view.paused && !self.view.at_end
    }

    pub fn at_end(&self) -> bool {
        self.view.at_end
    }

    /// 화면에 보여줄 현재 위치. 탐색 중이면 가려는 위치를 돌려준다.
    pub fn position(&self) -> f64 {
        self.queued
            .or(self.in_flight.as_ref().map(|seek| seek.target))
            .unwrap_or(self.view.position)
    }

    pub fn paint(&self, ui: &egui::Ui, rect: egui::Rect) {
        let renderer = self.renderer.clone();
        let new_frames = self.new_frames.clone();
        let hidden = self.hidden;
        if hidden {
            ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
        }
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
            let viewport = info.viewport_in_pixels();
            renderer
                .lock()
                .unwrap()
                .draw(painter, &viewport, &new_frames, hidden);
        });
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(callback),
        });
    }

    pub fn shutdown(&mut self, gl: Option<&glow::Context>) {
        let _ = self.requests.send(Request::Quit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let mut renderer = self.renderer.lock().unwrap();
        if let Some(mut context) = renderer.context.take() {
            // RenderContext는 콜백을 먼저 해제한 뒤 mpv 쪽을 정리한다.
            // 그 사이에 불려도 안전하도록 아무것도 참조하지 않는 콜백으로 바꿔 둔다.
            context.set_update_callback(|| {});
        }
        if let (Some(gl), Some(target)) = (gl, renderer.target.take()) {
            unsafe {
                gl.delete_framebuffer(target.fbo);
                gl.delete_texture(target.texture);
            }
        }
    }
}

impl Renderer {
    fn draw(
        &mut self,
        painter: &egui_glow::Painter,
        viewport: &egui::epaint::ViewportInPixels,
        new_frames: &AtomicU64,
        hidden: bool,
    ) {
        let gl = painter.gl();
        let size = (viewport.width_px.max(1), viewport.height_px.max(1));
        let resized = self.target.as_ref().is_none_or(|t| t.size != size);
        if resized {
            if let Some(old) = self.target.take() {
                unsafe {
                    gl.delete_framebuffer(old.fbo);
                    gl.delete_texture(old.texture);
                }
            }
            self.target = Some(unsafe { create_target(gl, size) });
        }
        let (Some(context), Some(target)) = (&self.context, &self.target) else {
            return;
        };

        let new_frame = context
            .update()
            .is_ok_and(|flags| flags & mpv_render_update::Frame != 0);
        // 가린 동안에도 계속 그려 두어, 걷을 때 앞 영상의 화면이 남아 있지 않게 한다.
        if new_frame || resized || hidden {
            if let Err(error) =
                context.render::<ProcLoader>(target.fbo.0.get() as i32, size.0, size.1, true)
            {
                eprintln!("render: {error}");
            }
            if new_frame {
                new_frames.fetch_add(1, Ordering::Relaxed);
            }
        }

        if hidden {
            unsafe { gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo()) };
            return;
        }
        unsafe {
            let (x, y) = (viewport.left_px, viewport.from_bottom_px);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, painter.intermediate_fbo());
            gl.blit_framebuffer(
                0,
                0,
                size.0,
                size.1,
                x,
                y,
                x + size.0,
                y + size.1,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
        }
    }
}

unsafe fn create_target(gl: &glow::Context, size: (i32, i32)) -> Target {
    unsafe {
        let texture = gl.create_texture().expect("texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            size.0,
            size.1,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR as i32,
        );
        let fbo = gl.create_framebuffer().expect("framebuffer");
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(texture),
            0,
        );
        Target { fbo, texture, size }
    }
}
