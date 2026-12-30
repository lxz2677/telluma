//! macOS native real-time streaming speech recognition (`AVAudioEngine` + `SFSpeechRecognizer`).
//!
//! Architecture:
//! - Explicitly checks & requests both Microphone (`AVCaptureDevice`) and Speech Recognition
//!   (`SFSpeechRecognizer`) TCC permissions before touching `AVAudioEngine::inputNode()`, avoiding
//!   false-negative permission errors on first launch.
//! - Keeps a single `AVAudioEngine` microphone tap running across step transitions and periodic
//!   task rotations, swapping only the active `SFSpeechAudioBufferRecognitionRequest` pointer so
//!   there are zero audio dropouts or mic clicks.
//! - Uses monotonically increasing task generation counters so stale callbacks from cancelled
//!   or previous-step tasks are ignored deterministically.
//! - Schedules delayed retries instead of dropping task rotations during backoff windows, caps
//!   consecutive transient failures, debounces audio-route notifications, and never panics inside
//!   Objective-C callback blocks.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ProtocolObject};
use objc2::{AnyThread, msg_send};
use objc2_avf_audio::{AVAudioEngine, AVAudioNode, AVAudioPCMBuffer, AVAudioTime};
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

/// Maximum consecutive transient errors without any recognized transcript before aborting and
/// releasing the microphone so we never spin endlessly.
const MAX_CONSECUTIVE_TRANSIENT_ERRORS: u32 = 5;

/// Coalescing window for rapid `AVAudioEngineConfigurationChangeNotification` bursts when
/// plugging/unplugging USB microphones or switching Bluetooth/AirPods routes.
const AUDIO_CONFIG_DEBOUNCE: Duration = Duration::from_millis(160);

/// `AVAuthorizationStatus` values from AVFoundation (`AVCaptureDevice.h`).
const AV_AUTH_NOT_DETERMINED: isize = 0;
const AV_AUTH_AUTHORIZED: isize = 3;

struct SendObj<T>(T);
unsafe impl<T> Send for SendObj<T> {}
unsafe impl<T> Sync for SendObj<T> {}

fn lock_unpoisoned<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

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
    consecutive_transient_errors: u32,
    on_device: bool,
}

struct SpeechRuntime {
    stopped: AtomicBool,
    generation: AtomicU64,
    rotate_scheduled: AtomicBool,
    config_rebuild_pending: AtomicBool,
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
            rotate_scheduled: AtomicBool::new(false),
            config_rebuild_pending: AtomicBool::new(false),
            tap_request: Mutex::new(None),
            state: Mutex::new(EngineState {
                locale_id: locale_id.to_string(),
                contextual_hints,
                recognizer: None,
                audio_engine: None,
                active: None,
                config_observer: None,
                last_restart_at: None,
                consecutive_transient_errors: 0,
                on_device: false,
            }),
            on_event,
        });

        runtime.emit(SpeechEvent::Status(SpeechStatus::Starting));

        if !has_required_usage_descriptions() {
            runtime.emit(SpeechEvent::Status(SpeechStatus::MissingUsageDescription));
            return Self { runtime };
        }

        runtime.request_microphone_then_speech_authorization();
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
                let mut st = lock_unpoisoned(&rt.state);
                st.contextual_hints = contextual_hints;
                st.consecutive_transient_errors = 0;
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
                let mut st = lock_unpoisoned(&rt.state);
                let changed = st.locale_id != locale_owned;
                st.locale_id = locale_owned;
                st.contextual_hints = contextual_hints;
                st.consecutive_transient_errors = 0;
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

    /// Step 1 of TCC authorization: ensure Microphone access is granted before touching
    /// `AVAudioEngine::inputNode()` (which otherwise returns a 0 Hz format while prompting).
    fn request_microphone_then_speech_authorization(self: &Arc<Self>) {
        let Some(av_capture_device) = AnyClass::get(c"AVCaptureDevice") else {
            self.request_speech_authorization();
            return;
        };
        let media_type = NSString::from_str("soun"); // AVMediaTypeAudio
        let status: isize = unsafe {
            msg_send![av_capture_device, authorizationStatusForMediaType: &*media_type]
        };

        match status {
            AV_AUTH_AUTHORIZED => self.request_speech_authorization(),
            AV_AUTH_NOT_DETERMINED => {
                let rt = self.clone();
                let block = RcBlock::new(move |granted: Bool| {
                    if rt.stopped.load(Ordering::Acquire) {
                        return;
                    }
                    if granted.as_bool() {
                        let rt2 = rt.clone();
                        run_on_main_queue(move || rt2.request_speech_authorization());
                    } else {
                        rt.emit(SpeechEvent::Status(SpeechStatus::PermissionDenied));
                    }
                });
                unsafe {
                    let _: () = msg_send![
                        av_capture_device,
                        requestAccessForMediaType: &*media_type,
                        completionHandler: &*block
                    ];
                }
            }
            _ => {
                self.emit(SpeechEvent::Status(SpeechStatus::PermissionDenied));
            }
        }
    }

    /// Step 2 of TCC authorization: verify / request `SFSpeechRecognizer` permission.
    fn request_speech_authorization(self: &Arc<Self>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let auth = unsafe { SFSpeechRecognizer::authorizationStatus() };
        match auth {
            SFSpeechRecognizerAuthorizationStatus::Authorized => {
                let rt = self.clone();
                run_on_main_queue(move || rt.begin_listening());
            }
            SFSpeechRecognizerAuthorizationStatus::NotDetermined => {
                let rt = self.clone();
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
                self.emit(SpeechEvent::Status(SpeechStatus::PermissionDenied));
            }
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
        } else {
            self.release_audio_and_active_task();
        }
    }

    fn init_recognizer(&self) -> bool {
        let locale_id = {
            let st = lock_unpoisoned(&self.state);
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
            let mut st = lock_unpoisoned(&self.state);
            st.recognizer = Some(SendObj(recognizer));
            st.on_device = on_device;
        }
        true
    }

    fn start_audio_engine(self: &Arc<Self>) -> bool {
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        self.stop_audio_engine_only();

        let engine = unsafe { AVAudioEngine::new() };
        let input_node = unsafe { engine.inputNode() };
        let format = unsafe { input_node.outputFormatForBus(0) };
        let sample_rate = unsafe { format.sampleRate() };
        let channels = unsafe { format.channelCount() };
        if sample_rate <= 0.0 || channels == 0 {
            self.emit(SpeechEvent::Status(SpeechStatus::Unavailable(
                "No active audio input device detected".to_string(),
            )));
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
        // with a 160ms coalescing debounce so bursts of notifications rebuild the graph once.
        let rt_for_cfg = Arc::downgrade(self);
        let cfg_block = RcBlock::new(move |_note: NonNull<NSNotification>| {
            let Some(rt) = rt_for_cfg.upgrade() else {
                return;
            };
            if rt.stopped.load(Ordering::Acquire) {
                return;
            }
            if rt
                .config_rebuild_pending
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return;
            }
            let rt2 = rt.clone();
            std::thread::spawn(move || {
                std::thread::sleep(AUDIO_CONFIG_DEBOUNCE);
                run_on_main_queue(move || {
                    rt2.config_rebuild_pending.store(false, Ordering::Release);
                    if !rt2.stopped.load(Ordering::Acquire) && rt2.start_audio_engine() {
                        rt2.rotate_recognition_task();
                    }
                });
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

        // Re-check `stopped` while holding the state lock so a concurrent `shutdown()` can never
        // race with `start_audio_engine()` and leak a running engine or notification observer.
        let aborted = {
            let mut st = lock_unpoisoned(&self.state);
            if self.stopped.load(Ordering::Acquire) {
                true
            } else {
                st.audio_engine = Some(SendObj(engine.clone()));
                st.config_observer = Some(SendObj(observer.clone()));
                false
            }
        };
        if aborted {
            let raw: &AnyObject = unsafe { &*(Retained::as_ptr(&observer).cast::<AnyObject>()) };
            unsafe {
                center.removeObserver(raw);
                let node: &AVAudioNode = &input_node;
                node.removeTapOnBus(0);
                if engine.isRunning() {
                    engine.stop();
                }
            }
            return false;
        }

        true
    }

    fn rotate_recognition_task(self: &Arc<Self>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        self.rotate_scheduled.store(false, Ordering::Release);
        let my_gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;

        let (recognizer, on_device, hints, prev_active) = {
            let mut st = lock_unpoisoned(&self.state);
            let Some(rec) = st.recognizer.as_ref().map(|r| r.0.clone()) else {
                return;
            };
            st.last_restart_at = Some(Instant::now());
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
            let mut tap_req = lock_unpoisoned(&self.tap_request);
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
                        lock_unpoisoned(&rt.state).consecutive_transient_errors = 0;
                        rt.emit(SpeechEvent::Transcript { text, is_final });
                    }
                    if is_final {
                        should_rotate = true;
                    } else {
                        let st = lock_unpoisoned(&rt.state);
                        if let Some(active) = st.active.as_ref()
                            && active.started_at.elapsed() >= TASK_ROTATION_INTERVAL
                        {
                            should_rotate = true;
                        }
                    }
                }

                if !error.is_null() {
                    let err = unsafe { &*error };
                    let code = err.code();
                    // Transient silence / cancellation / session-expiry codes seamlessly rotate a
                    // fresh task, bounded by a consecutive-error cap so persistent failures stop cleanly.
                    if matches!(code, 203 | 209 | 216 | 301 | 1101 | 1107 | 1110) {
                        let err_count = {
                            let mut st = lock_unpoisoned(&rt.state);
                            st.consecutive_transient_errors =
                                st.consecutive_transient_errors.saturating_add(1);
                            st.consecutive_transient_errors
                        };
                        if err_count >= MAX_CONSECUTIVE_TRANSIENT_ERRORS {
                            let desc = err.localizedDescription().to_string();
                            let rt_err = rt.clone();
                            run_on_main_queue(move || {
                                rt_err.release_audio_and_active_task();
                                rt_err.emit(SpeechEvent::Status(SpeechStatus::Error(desc)));
                            });
                            return;
                        }
                        should_rotate = true;
                    } else {
                        let desc = err.localizedDescription().to_string();
                        let rt_err = rt.clone();
                        run_on_main_queue(move || {
                            rt_err.release_audio_and_active_task();
                            rt_err.emit(SpeechEvent::Status(SpeechStatus::Error(desc)));
                        });
                        return;
                    }
                }

                if should_rotate {
                    rt.schedule_task_rotation(my_gen);
                }
            },
        );

        let task = unsafe {
            recognizer.recognitionTaskWithRequest_resultHandler(&request, &result_block)
        };

        let aborted = {
            let mut st = lock_unpoisoned(&self.state);
            if self.stopped.load(Ordering::Acquire) {
                true
            } else {
                st.active = Some(ActiveTask {
                    request: SendObj(request.clone()),
                    task: SendObj(task.clone()),
                    started_at: Instant::now(),
                });
                false
            }
        };
        if aborted {
            unsafe {
                request.endAudio();
                task.cancel();
            }
            return;
        }

        self.emit(SpeechEvent::Status(SpeechStatus::Listening { on_device }));
    }

    /// Schedule a task rotation immediately or after the remaining backoff delay so a finished
    /// task is never silently dropped inside the backoff window.
    fn schedule_task_rotation(self: &Arc<Self>, expected_gen: u64) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if self
            .rotate_scheduled
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }

        let delay = {
            let st = lock_unpoisoned(&self.state);
            st.last_restart_at
                .and_then(|t| ERROR_RESTART_BACKOFF.checked_sub(t.elapsed()))
                .unwrap_or(Duration::ZERO)
        };

        let rt = self.clone();
        if delay.is_zero() {
            run_on_main_queue(move || {
                rt.rotate_scheduled.store(false, Ordering::Release);
                if !rt.stopped.load(Ordering::Acquire)
                    && rt.generation.load(Ordering::Acquire) == expected_gen
                {
                    rt.rotate_recognition_task();
                }
            });
        } else {
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                run_on_main_queue(move || {
                    rt.rotate_scheduled.store(false, Ordering::Release);
                    if !rt.stopped.load(Ordering::Acquire)
                        && rt.generation.load(Ordering::Acquire) == expected_gen
                    {
                        rt.rotate_recognition_task();
                    }
                });
            });
        }
    }

    fn stop_audio_engine_only(&self) {
        let (engine, observer) = {
            let mut st = lock_unpoisoned(&self.state);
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

    /// Release microphone capture and active recognition task on fatal errors without preventing
    /// the error status event from being delivered.
    fn release_audio_and_active_task(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.rotate_scheduled.store(false, Ordering::Release);
        {
            let mut tap_req = lock_unpoisoned(&self.tap_request);
            *tap_req = None;
        }
        let active = {
            let mut st = lock_unpoisoned(&self.state);
            st.active.take()
        };
        if let Some(old) = active {
            unsafe {
                old.request.0.endAudio();
                old.task.0.cancel();
            }
        }
        self.stop_audio_engine_only();
    }

    fn shutdown(&self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        self.release_audio_and_active_task();
        let mut st = lock_unpoisoned(&self.state);
        st.recognizer = None;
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
        let mut guard = lock_unpoisoned(&cell);
        if let Some(job) = guard.take() {
            job();
        }
    });
    unsafe {
        NSOperationQueue::mainQueue().addOperationWithBlock(&block);
    }
}
