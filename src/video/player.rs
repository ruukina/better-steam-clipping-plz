//! Connects the libmpv player to egui's OpenGL surface.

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
use libmpv2::{Format, Mpv};

use crate::steam::markers::{self, SteamMarker};
use crate::video::mpv_render::RenderContext;
use crate::video::playlist::{self, PlaylistDir};
use crate::video::timeline::Timeline;

struct Target {
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: (i32, i32),
}

struct Renderer {
    context: Option<RenderContext>,
    target: Option<Target>,
}

// The render context is only used in egui's paint callback and in on_exit, and both run on the UI
// thread.
unsafe impl Send for Renderer {}

/// Playback state, updated by the worker thread and read by the UI thread.
#[derive(Default, Clone)]
struct State {
    loaded: bool,
    failed: bool,
    paused: bool,
    at_end: bool,
    position: f64,
    restarts: u64,
    /// Whether the video is decoded on the GPU. `None` until decoding starts.
    gpu_decoding: Option<bool>,
}

enum Request {
    /// `session.mpd` of the video.
    Open(PathBuf),
    Seek(f64),
    /// Seek quickly to the keyframe at this time.
    SeekKeyframe(f64),
    Pause(bool),
    Mute(bool),
    /// Close the video and clear the screen.
    Close,
    /// Stop at this time as if the video ended there. `None` plays to the end.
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
    /// Whether the video could not be opened, or its files disappeared while it was open.
    unreadable: bool,
    /// Whether the screen is covered, to hide the picture of a video that was closed or could not
    /// be played. Uncovered when the first frame of the next video is ready.
    hidden: bool,
    /// The open video. It is dropped when the video is closed or another is opened, which ends the
    /// thread watching its files.
    opened: Option<Arc<()>>,
    /// The frame to pause at when playback reaches it.
    pause_at: Option<usize>,
    /// `pause_at` if playback is before it. This is where mpv stops.
    stop: Option<usize>,
    /// Whether to start playing when the seek in progress has finished.
    starting: bool,
    in_flight: Option<InFlight>,
    queued: Option<f64>,
}

/// A time at which `frame` is shown and the next frame is not.
fn stop_time(timeline: &Timeline, frame: usize) -> f64 {
    (timeline.time(frame) + timeline.end_time(frame)) / 2.0
}

struct InFlight {
    target: f64,
    /// Whether this is a keyframe seek.
    keyframe: bool,
    frames_before: u64,
    restarts_before: u64,
    restarted_at: Option<Instant>,
}

/// Seconds added when seeking to a keyframe.
///
/// Segment lengths in the playlist differ slightly from the real ones, and in some videos the sound
/// starts up to about 0.18 seconds after the picture. Seeking to the exact time of a keyframe could
/// land on the keyframe of the segment before. This is larger than those differences and much
/// smaller than the time between keyframes.
const KEYFRAME_MARGIN: f64 = 0.5;

/// How often to check that the files of the open video still exist.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

const TIME_POS: u64 = 1;
const PAUSE: u64 = 2;
const EOF_REACHED: u64 = 3;
const HWDEC_CURRENT: u64 = 4;

/// `decoder` is mpv's `hwdec-current`, which is the name of the GPU decoder, or `no` on the CPU.
fn on_gpu(decoder: &str) -> bool {
    decoder != "no"
}

/// All calls that wait for the mpv core are made on this thread. If the UI thread, which renders,
/// waited for the core, both would hang ("Threading" in mpv/render.h).
fn run_worker(
    mpv: &'static Mpv,
    requests: Receiver<Request>,
    state: Arc<Mutex<State>>,
    playlists: PlaylistDir,
    repaint: egui::Context,
) {
    // Where to stop when playing to the end. In clips cut in Steam, this is before the end of the
    // file.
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
                Request::Mute(muted) => mpv.set_property("mute", muted),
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
                // mpv does not report a change if the previous video was decoded the same way.
                let decoder = mpv.get_property::<String>("hwdec-current").ok();
                let mut state = state.lock().unwrap();
                state.position = position;
                state.at_end = at_end;
                state.gpu_decoding = decoder.as_deref().map(on_gpu);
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
                    (HWDEC_CURRENT, PropertyData::Str(decoder)) => {
                        state.gpu_decoding = Some(on_gpu(decoder));
                    }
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
            // Use the recorded times as they are, so that positions do not shift when the picture
            // and sound start at different times.
            init.set_option("rebase-start-time", false)?;
            init.set_option("video-timing-offset", "0")?;
            // libmpv built without scripts does not have these options.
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
            ("hwdec-current", Format::String, HWDEC_CURRENT),
        ] {
            mpv.observe_property(name, format, id)
                .map_err(|e| format!("observe {name}: {e}"))?;
        }

        let loader = cc.get_proc_address.clone().ok_or("no OpenGL loader")?;
        let repaint = cc.egui_ctx.clone();
        let context = RenderContext::new(mpv, &*loader, move || repaint.request_repaint())
            .map_err(|e| format!("mpv render context: {e}"))?;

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
            pause_at: None,
            stop: None,
            starting: false,
            in_flight: None,
            queued: None,
        })
    }

    /// Closes the video and shows a black screen until the next one is opened.
    pub fn close(&mut self) {
        self.reset();
        self.incoming = channel().1;
        self.pause();
        let _ = self.requests.send(Request::Close);
    }

    /// Forgets the state of the previous video.
    fn reset(&mut self) {
        self.in_flight = None;
        self.queued = None;
        self.pause_at = None;
        self.stop = None;
        self.starting = false;
        self.timeline = None;
        self.unreadable = false;
        self.opened = None;
        self.view = State::default();
        *self.state.lock().unwrap() = State::default();
    }

    /// Opens a video and plays it from the start. `steam` is the Steam folder.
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
                    let markers = markers::read(&manifest, &timeline, steam.as_deref());
                    send(Ok((timeline, markers)));
                    segments
                }
                Err(error) => return send(Err(error)),
            };
            // Steam deletes background recordings from the beginning, so checking the first segment
            // is enough.
            while watching.strong_count() > 0 {
                if !segments[0].is_file() {
                    return send(Err(io::ErrorKind::NotFound.into()));
                }
                std::thread::sleep(WATCH_INTERVAL);
            }
        });
    }

    /// Takes the state from the worker thread and starts the next action if one is waiting.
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
        self.pause_at_stop();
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
            // It stopped at another keyframe nearby.
            self.send_seek(target, false);
        } else {
            self.set_stop(target);
            if self.starting {
                self.play();
            }
        }
    }

    /// Pauses when playback has reached the frame to pause at, and shows that frame.
    fn pause_at_stop(&mut self) {
        if !self.seeking()
            && self.view.at_end
            && let (Some(stop), Some(timeline)) = (self.stop, &self.timeline)
        {
            let time = timeline.time(stop);
            self.pause();
            self.start_seek(time);
        }
    }

    /// Pauses when playback reaches `frame`. Playing on from there does not pause again.
    pub fn pause_at(&mut self, frame: Option<usize>) {
        if self.pause_at != frame {
            self.pause_at = frame;
            if !self.seeking() {
                self.set_stop(self.view.position);
            }
        }
    }

    /// Tells mpv where to stop when playing from `position`.
    fn set_stop(&mut self, position: f64) {
        let Some(timeline) = &self.timeline else {
            return;
        };
        let position = timeline.nearest(position);
        let stop = self.pause_at.filter(|frame| position < *frame);
        if self.stop != stop {
            self.stop = stop;
            let time = stop.map(|frame| stop_time(timeline, frame));
            let _ = self.requests.send(Request::StopAt(time));
        }
    }

    /// Seeks to the exact frame. If the previous seek has not finished, only the latest position is
    /// remembered.
    pub fn seek(&mut self, target: f64) {
        if let Some(seek) = &self.in_flight {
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
        // Otherwise mpv would stop right after the seek.
        if let (Some(stop), Some(timeline)) = (self.stop, &self.timeline)
            && timeline.nearest(target) >= stop
        {
            self.stop = None;
            let _ = self.requests.send(Request::StopAt(None));
        }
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

    /// Starts playing, after the seek in progress if there is one. Starting earlier could play past
    /// the frame to pause at.
    pub fn play(&mut self) {
        self.starting = self.seeking();
        if !self.starting {
            let _ = self.requests.send(Request::Pause(false));
        }
    }

    pub fn pause(&mut self) {
        self.starting = false;
        let _ = self.requests.send(Request::Pause(true));
    }

    pub fn mute(&mut self, muted: bool) {
        let _ = self.requests.send(Request::Mute(muted));
    }

    /// Only has a value once the video is ready to play and edit.
    pub fn timeline(&self) -> Option<Arc<Timeline>> {
        self.timeline.clone().filter(|_| self.view.loaded)
    }

    /// Reads the names of the Steam markers again, in the current language.
    pub fn reload_steam_markers(&mut self, manifest: &Path, steam: Option<&Path>) {
        if let Some(timeline) = &self.timeline {
            self.steam_markers = markers::read(manifest, timeline, steam).into();
        }
    }

    /// Steam markers of the open video. Only correct while `timeline` has a value.
    pub fn steam_markers(&self) -> Arc<[SteamMarker]> {
        self.steam_markers.clone()
    }

    pub fn failed(&self) -> bool {
        self.view.failed || self.unreadable
    }

    pub fn playing(&self) -> bool {
        self.starting || (self.view.loaded && !self.view.paused && !self.view.at_end)
    }

    /// Whether the open video is decoded on the GPU. `None` if this is not known yet.
    pub fn gpu_decoding(&self) -> Option<bool> {
        self.view.gpu_decoding.filter(|_| self.view.loaded)
    }

    pub fn at_end(&self) -> bool {
        self.view.at_end
    }

    /// The current position to show. During a seek, this is the target.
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
        renderer.context = None;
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

        let new_frame = context.has_new_frame();
        // Keep drawing while covered, so that nothing of the previous video is left when it is
        // uncovered.
        if new_frame || resized || hidden {
            if let Err(error) = context.render(target.fbo.0.get() as i32, size) {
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
