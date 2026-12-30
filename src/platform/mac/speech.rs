//! macOS native real-time streaming speech recognition (`AVAudioEngine` + `SFSpeechRecognizer`).
//!
//! Architecture:
//! - Keeps a single `AVAudioEngine` microphone tap running across step transitions and periodic
//!   task rotations, swapping only the active `SFSpeechAudioBufferRecognitionRequest` pointer so
//!   there are zero audio dropouts or mic clicks.
//! - Uses monotonically increasing task generation counters so stale callbacks from cancelled
//!   or previous-step tasks are ignored deterministically.
//! - Prefers Apple's on-device recognition (`requiresOnDeviceRecognition = true`) whenever
//!   available for low latency and full privacy, and disables dynamic punctuation insertion to
//!   eliminate Chinese tail-rewrite jitter.
//! - Safely guards against missing `Info.plist` usage descriptions (e.g. unbundled `cargo run`)
//!   so TCC never aborts the process.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_avf_audio::{
    AVAudioEngine, AVAudioNode, AVAudioPCMBuffer, AVAudioTime,
};
use objc2_foundation::{
    NSArray, NSBundle, NSError, NSLocale, NSNotification, NSNotificationCenter, NSObjectProtocol,
    NSOperationQueue, NSString,
};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognitionTaskHint, SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};

use crate::platform::{SpeechEvent, SpeechStatus};

/// Rotate long-running recognition tasks proactively before Apple's ~60s session window or
/// internal lattice bloat can stall partial result delivery.
const TASK_ROTATION_INTERVAL: Duration = Duration::from_secs(48);

/// Minimum spacing between automatic restarts after transient ASR errors (e.g. silence timeout).
const ERROR_RESTART_BACKOFF: Duration = Duration::from_millis(350);

struct SendObj<T>(T);
unsafe impl<T> Send for SendObj<T> {}
unsafe impl<T> Sync for SendObj<T> {}

struct ActiveTask {
    request: SendObj<Retained<SFSpeechAudioBufferRecognitionRequest>>,
    task: SendObj<Retained<SFSpeechRecognitionTask>>,
    started_at: Instant,
}

struct EngineState {
    locale_id: String,
    contextual_hints: Vec<String>,
    recognizer: Option<SendObj<Retained<SFSpeechRecognizer>>>,
    audio_engine: Option<SendObj<Retained<AVAudioEngine>>>,
    active: Option<ActiveTask>,
    config_observer: Option<SendObj<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    last_restart_at: Option<Instant>,
    on_device: bool,
}

struct SpeechRuntime {
    stopped: AtomicBool,
    generation: AtomicU64,
    /// Shared request pointer read from the CoreAudio tap callback without blocking heavy locks.
    tap_request: Mutex<Option<SendObj<Retained<SFSpeechAudioBufferRecognitionRequest>>>>,
    state: Mutex<EngineState>,
    on_event: Arc<dyn Fn(SpeechEvent) + Send + Sync + 'static>,
}

/// Active macOS speech recognition session. Dropping this handle stops audio capture and
/// cancels any in-flight `SFSpeechRecognitionTask` immediately.
pub struct SpeechSession {
    runtime: Arc<SpeechRuntime>,
}

impl SpeechSession {
    /// Start a live streaming speech recognition session for `locale_id` (e.g. `"zh-CN"` / `"en-US"`).
    pub fn start(
        locale_id: &str,
        contextual_hints: Vec<String>,
        on_event: impl Fn(SpeechEvent) + Send + Sync + 'static,
    ) -> Self {
        let on_event: Arc<dyn Fn(SpeechEvent) + Send + Sync + 'static> = Arc::new(on_event);
        let runtime = Arc::new(SpeechRuntime {
            stopped: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            tap_request: Mutex::new(None),
            state: Mutex::new(EngineState {
                locale_id: locale_id.to_string(),
                contextual_hints,
                recognizer: None,
                audio_engine: None,
                active: None,
                config_observer: None,
                last_restart_at: None,
                on_device: false,
            }),
            on_event,
        });

        runtime.emit(SpeechEvent::Status(SpeechStatus::Starting));

        if !has_required_usage_descriptions() {
            runtime.emit(SpeechEvent::Status(SpeechStatus::MissingUsageDescription));
            return Self { runtime };
        }

        let auth = unsafe { SFSpeechRecognizer::authorizationStatus() };
        match auth {
            SFSpeechRecognizerAuthorizationStatus::Authorized => {
                let rt = runtime.clone();
                run_on_main_queue(move || rt.begin_listening());
            }
            SFSpeechRecognizerAuthorizationStatus::NotDetermined => {
                let rt = runtime.clone();
                let block = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
                    if rt.stopped.load(Ordering::Acquire) {
                        return;
                    }
                    match status {
                        SFSpeechRecognizerAuthorizationStatus::Authorized => {
                            let rt2 = rt.clone();
                            run_on_main_queue(move || rt2.begin_listening());
                        }
                        _ => {
                            rt.emit(SpeechEvent::Status(SpeechStatus::PermissionDenied));
                        }
                    }
                });
                unsafe {
                    SFSpeechRecognizer::requestAuthorization(&block);
                }
            }
            SFSpeechRecognizerAuthorizationStatus::Denied
            | SFSpeechRecognizerAuthorizationStatus::Restricted
            | _ => {
                runtime.emit(SpeechEvent::Status(SpeechStatus::PermissionDenied));
            }
        }

        Self { runtime }
    }

    /// Seamlessly rotate the recognition task on step transitions (clearing old-step partial
    /// transcripts and refreshing contextual vocabulary hints) without interrupting the microphone.
    pub fn reset_utterance(&self, contextual_hints: Vec<String>) {
        if self.runtime.stopped.load(Ordering::Acquire) {
            return;
        }
        let rt = self.runtime.clone();
        run_on_main_queue(move || {
            if rt.stopped.load(Ordering::Acquire) {
                return;
            }
            let audio_running = {
                let mut st = rt.state.lock().unwrap();
                st.contextual_hints = contextual_hints;
                st.audio_engine.is_some()
            };
            if audio_running {
                rt.rotate_recognition_task();
            }
        });
    }

    /// Switch recognition locale (e.g. `"zh-CN"` <-> `"en-US"`) and refresh contextual hints.
    pub fn set_locale(&self, locale_id: &str, contextual_hints: Vec<String>) {
        if self.runtime.stopped.load(Ordering::Acquire) {
            return;
        }
        let locale_owned = locale_id.to_string();
        let rt = self.runtime.clone();
        run_on_main_queue(move || {
            if rt.stopped.load(Ordering::Acquire) {
                return;
            }
            let (changed, audio_running) = {
                let mut st = rt.state.lock().unwrap();
                let changed = st.locale_id != locale_owned;
                st.locale_id = locale_owned;
                st.contextual_hints = contextual_hints;
                if changed {
                    st.recognizer = None;
                }
                (changed, st.audio_engine.is_some())
            };
            if audio_running {
                if changed {
                    rt.ensure_recognizer_and_rotate();
                } else {
                    rt.rotate_recognition_task();
                }
            }
        });
    }

    /// Stop audio capture and release all speech recognition resources immediately.
    pub fn stop(&self) {
        self.runtime.shutdown();
    }
}

impl Drop for SpeechSession {
    fn drop(&mut self) {
        self.runtime.shutdown();
    }
}

impl SpeechRuntime {
    fn emit(&self, ev: SpeechEvent) {
        if !self.stopped.load(Ordering::Acquire) {
            (self.on_event)(ev);
        }
    }

    fn begin_listening(self: &Arc<Self>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if !self.init_recognizer() {
            return;
        }
        if !self.start_audio_engine() {
            return;
        }
        self.rotate_recognition_task();
    }

    fn ensure_recognizer_and_rotate(self: &Arc<Self>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if self.init_recognizer() {
            self.rotate_recognition_task();
        }
    }

    fn init_recognizer(&self) -> bool {
        let locale_id = {
            let st = self.state.lock().unwrap();
            st.locale_id.clone()
        };
        let ns_locale_id = NSString::from_str(&locale_id);
        let locale = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &ns_locale_id);
        let recognizer = unsafe {
            SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
                .or_else(|| SFSpeechRecognizer::init(SFSpeechRecognizer::alloc()))
        };
        let Some(recognizer) = recognizer else {
            self.emit(SpeechEvent::Status(SpeechStatus::Unavailable(format!(
                "Speech recognizer unavailable for locale {locale_id}"
            ))));
            return false;
        };

        let is_available = unsafe { recognizer.isAvailable() };
        if !is_available {
            self.emit(SpeechEvent::Status(SpeechStatus::Unavailable(
                "macOS Speech Recognition service is currently unavailable".to_string(),
            )));
            return false;
        }

        let on_device = unsafe { recognizer.supportsOnDeviceRecognition() };
        {
            let mut st = self.state.lock().unwrap();
            st.recognizer = Some(SendObj(recognizer));
            st.on_device = on_device;
        }
        true
    }

    fn start_audio_engine(self: &Arc<Self>) -> bool {
        self.stop_audio_engine_only();

        let engine = unsafe { AVAudioEngine::new() };
        let input_node = unsafe { engine.inputNode() };
        let format = unsafe { input_node.outputFormatForBus(0) };
        let sample_rate = unsafe { format.sampleRate() };
        let channels = unsafe { format.channelCount() };
        if sample_rate <= 0.0 || channels == 0 {
            self.emit(SpeechEvent::Status(SpeechStatus::PermissionDenied));
            return false;
        }

        let rt_for_tap = Arc::downgrade(self);
        let tap_block = RcBlock::new(
            move |buffer: NonNull<AVAudioPCMBuffer>, _when: NonNull<AVAudioTime>| {
                let Some(rt) = rt_for_tap.upgrade() else {
                    return;
                };
                if rt.stopped.load(Ordering::Acquire) {
                    return;
                }
                if let Ok(guard) = rt.tap_request.try_lock()
                    && let Some(req) = guard.as_ref()
                {
                    unsafe {
                        req.0.appendAudioPCMBuffer(buffer.as_ref());
                    }
                }
            },
        );
        let tap_ptr = RcBlock::as_ptr(&tap_block);

        unsafe {
            // `AVAudioInputNode` inherits `AVAudioNode`; deref cleanly via `&AVAudioNode`.
            let node: &AVAudioNode = &input_node;
            node.removeTapOnBus(0);
            node.installTapOnBus_bufferSize_format_block(0, 1024, Some(&format), tap_ptr);
            engine.prepare();
        }

        if let Err(err) = unsafe { engine.startAndReturnError() } {
            unsafe {
                let node: &AVAudioNode = &input_node;
                node.removeTapOnBus(0);
            }
            let msg = err.localizedDescription().to_string();
            self.emit(SpeechEvent::Status(SpeechStatus::Unavailable(msg)));
            return false;
        }

        // Observe audio hardware route changes (e.g. plugging in USB mic or switching AirPods)
        // so the capture graph rebuilds cleanly instead of silently stalling.
        let rt_for_cfg = Arc::downgrade(self);
        let cfg_block = RcBlock::new(move |_note: NonNull<NSNotification>| {
            let Some(rt) = rt_for_cfg.upgrade() else {
                return;
            };
            if rt.stopped.load(Ordering::Acquire) {
                return;
            }
            let rt2 = rt.clone();
            run_on_main_queue(move || {
                if !rt2.stopped.load(Ordering::Acquire) && rt2.start_audio_engine() {
                    rt2.rotate_recognition_task();
                }
            });
        });
        let center = NSNotificationCenter::defaultCenter();
        let cfg_name = NSString::from_str("AVAudioEngineConfigurationChangeNotification");
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(&cfg_name),
                Some(&*engine),
                Some(&NSOperationQueue::mainQueue()),
                &cfg_block,
            )
        };

        {
            let mut st = self.state.lock().unwrap();
            st.audio_engine = Some(SendObj(engine));
            st.config_observer = Some(SendObj(observer));
        }

        true
    }

    fn rotate_recognition_task(self: &Arc<Self>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let my_gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;

        let (recognizer, on_device, hints, prev_active) = {
            let mut st = self.state.lock().unwrap();
            let Some(rec) = st.recognizer.as_ref().map(|r| r.0.clone()) else {
                return;
            };
            let prev = st.active.take();
            (rec, st.on_device, st.contextual_hints.clone(), prev)
        };

        let request = unsafe { SFSpeechAudioBufferRecognitionRequest::new() };
        unsafe {
            request.setShouldReportPartialResults(true);
            request.setTaskHint(SFSpeechRecognitionTaskHint::Dictation);
            request.setAddsPunctuation(false);
            if on_device {
                request.setRequiresOnDeviceRecognition(true);
            }
            if !hints.is_empty() {
                let ns_hints: Vec<Retained<NSString>> = hints
                    .iter()
                    .take(48)
                    .map(|h| NSString::from_str(h))
                    .collect();
                let hint_refs: Vec<&NSString> = ns_hints.iter().map(|s| &**s).collect();
                let array = NSArray::from_slice(&hint_refs);
                request.setContextualStrings(&array);
            }
        }

        // Swap the audio tap target immediately before cancelling the old task so zero audio
        // frames are lost across rotation boundaries.
        {
            let mut tap_req = self.tap_request.lock().unwrap();
            *tap_req = Some(SendObj(request.clone()));
        }

        if let Some(old) = prev_active {
            unsafe {
                old.request.0.endAudio();
                old.task.0.cancel();
            }
        }

        let rt_weak = Arc::downgrade(self);
        let result_block = RcBlock::new(
            move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                let Some(rt) = rt_weak.upgrade() else {
                    return;
                };
                if rt.stopped.load(Ordering::Acquire)
                    || rt.generation.load(Ordering::Acquire) != my_gen
                {
                    return;
                }

                let mut should_rotate = false;

                if !result.is_null() {
                    let res = unsafe { &*result };
                    let text = unsafe { res.bestTranscription().formattedString().to_string() };
                    let is_final = unsafe { res.isFinal() };
                    if !text.is_empty() {
                        rt.emit(SpeechEvent::Transcript { text, is_final });
                    }
                    if is_final {
                        should_rotate = true;
                    } else if let Ok(st) = rt.state.lock()
                        && let Some(active) = st.active.as_ref()
                        && active.started_at.elapsed() >= TASK_ROTATION_INTERVAL
                    {
                        should_rotate = true;
                    }
                }

                if !error.is_null() {
                    let err = unsafe { &*error };
                    let code = err.code();
                    // Transient silence / cancellation / session-expiry codes should seamlessly
                    // rotate a fresh task rather than aborting voice-follow mid-talk.
                    if matches!(code, 203 | 209 | 216 | 301 | 1101 | 1107 | 1110) {
                        should_rotate = true;
                    } else {
                        let desc = err.localizedDescription().to_string();
                        rt.emit(SpeechEvent::Status(SpeechStatus::Error(desc)));
                        return;
                    }
                }

                if should_rotate {
                    let allow_now = {
                        let mut st = rt.state.lock().unwrap();
                        let ok = st
                            .last_restart_at
                            .is_none_or(|t| t.elapsed() >= ERROR_RESTART_BACKOFF);
                        if ok {
                            st.last_restart_at = Some(Instant::now());
                        }
                        ok
                    };
                    if allow_now {
                        let rt2 = rt.clone();
                        run_on_main_queue(move || {
                            if !rt2.stopped.load(Ordering::Acquire)
                                && rt2.generation.load(Ordering::Acquire) == my_gen
                            {
                                rt2.rotate_recognition_task();
                            }
                        });
                    }
                }
            },
        );

        let task = unsafe {
            recognizer.recognitionTaskWithRequest_resultHandler(&request, &result_block)
        };

        {
            let mut st = self.state.lock().unwrap();
            if self.stopped.load(Ordering::Acquire) {
                unsafe {
                    request.endAudio();
                    task.cancel();
                }
                return;
            }
            st.active = Some(ActiveTask {
                request: SendObj(request),
                task: SendObj(task),
                started_at: Instant::now(),
            });
        }

        self.emit(SpeechEvent::Status(SpeechStatus::Listening { on_device }));
    }

    fn stop_audio_engine_only(&self) {
        let (engine, observer) = {
            let mut st = self.state.lock().unwrap();
            (st.audio_engine.take(), st.config_observer.take())
        };
        if let Some(obs) = observer {
            let center = NSNotificationCenter::defaultCenter();
            let raw: &AnyObject = unsafe { &*(Retained::as_ptr(&obs.0).cast::<AnyObject>()) };
            unsafe {
                center.removeObserver(raw);
            }
        }
        if let Some(eng) = engine {
            unsafe {
                let input_node = eng.0.inputNode();
                let node: &AVAudioNode = &input_node;
                node.removeTapOnBus(0);
                if eng.0.isRunning() {
                    eng.0.stop();
                }
            }
        }
    }

    fn shutdown(&self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut tap_req) = self.tap_request.lock() {
            *tap_req = None;
        }
        let active = {
            let mut st = self.state.lock().unwrap();
            st.active.take()
        };
        if let Some(old) = active {
            unsafe {
                old.request.0.endAudio();
                old.task.0.cancel();
            }
        }
        self.stop_audio_engine_only();
        if let Ok(mut st) = self.state.lock() {
            st.recognizer = None;
        }
    }
}

/// Verify that `Info.plist` declares both microphone and speech-recognition usage strings before
/// invoking Apple TCC APIs (prevents SIGABRT when running an unbundled `cargo run` binary).
fn has_required_usage_descriptions() -> bool {
    let bundle = NSBundle::mainBundle();
    let mic_key = NSString::from_str("NSMicrophoneUsageDescription");
    let speech_key = NSString::from_str("NSSpeechRecognitionUsageDescription");
    let has_mic = bundle.objectForInfoDictionaryKey(&mic_key).is_some();
    let has_speech = bundle.objectForInfoDictionaryKey(&speech_key).is_some();
    has_mic && has_speech
}

fn run_on_main_queue(f: impl FnOnce() + Send + 'static) {
    let cell = Mutex::new(Some(f));
    let block = RcBlock::new(move || {
        if let Ok(mut guard) = cell.lock()
            && let Some(job) = guard.take()
        {
            job();
        }
    });
    unsafe {
        NSOperationQueue::mainQueue().addOperationWithBlock(&block);
    }
}
