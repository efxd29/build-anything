//! Dispatcher GPUI untuk Android, ditulis sendiri.
//!
//! `gpui-fast` menyediakan `ThreadedDispatcher`, tetapi hanya di balik
//! feature `test-support`/`bench-support` (yang ikut menarik wayland/x11 +
//! proptest), jadi tidak bisa dipakai di build Android. Bentuknya mengikuti
//! dispatcher resmi itu: background = pool thread, foreground = antrean yang
//! dipompa thread `android_main`, timer = thread khusus yang menjalankan
//! runnable saat jatuh tempo (sama seperti ThreadedDispatcher).

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use gpui::{PlatformDispatcher, Priority, RunnableVariant};

/// Jumlah worker background. HP modern punya banyak core; GPUI di desktop
/// memakai pool sebesar jumlah core. Batasi agar tidak membanjiri HP kecil.
fn background_thread_count() -> usize {
    thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8)
}

struct TimerEntry {
    due: Instant,
    seq: u64,
    runnable: RunnableVariant,
}

// BinaryHeap adalah max-heap; bungkus dengan Reverse lewat Ord manual agar
// entri paling awal jatuh tempo berada di puncak.
impl PartialEq for TimerEntry {
    fn eq(&self, other: &Self) -> bool {
        self.due == other.due && self.seq == other.seq
    }
}
impl Eq for TimerEntry {}
impl PartialOrd for TimerEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TimerEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Terbalik: due terkecil = "terbesar" untuk BinaryHeap.
        Reverse((self.due, self.seq)).cmp(&Reverse((other.due, other.seq)))
    }
}

struct TimerQueue {
    state: Mutex<(BinaryHeap<TimerEntry>, u64)>,
    condvar: Condvar,
}

pub struct AndroidDispatcher {
    main_thread_id: ThreadId,
    main_sender: mpsc::Sender<RunnableVariant>,
    main_receiver: Mutex<mpsc::Receiver<RunnableVariant>>,
    background_sender: mpsc::Sender<RunnableVariant>,
    timers: Arc<TimerQueue>,
    /// Diisi platform setelah `AndroidApp` tersedia; membangunkan looper
    /// `poll_events` saat ada kerja foreground / frame yang diminta.
    waker: Mutex<Option<android_activity::AndroidAppWaker>>,
    /// True bila ada runnable foreground yang belum dipompa. Dipakai event
    /// loop untuk memilih timeout poll 0 vs blokir.
    main_work_pending: AtomicBool,
    /// Permintaan frame berikutnya. Atomik di dispatcher (bukan di
    /// `Shared` RefCell) karena `frame_waker`/`schedule_frame` dipanggil
    /// GPUI dari dalam update/render entity, saat borrow `Shared` bisa
    /// sedang dipegang pemanggil lain — meminjam RefCell di jalur itu
    /// panic "RefCell already borrowed" dan meracuni entity GPUI
    /// (log HP Ben 20 Des 2026, stuck splash).
    frame_requested: AtomicBool,
}

impl AndroidDispatcher {
    pub fn new() -> Arc<Self> {
        let (main_sender, main_receiver) = mpsc::channel::<RunnableVariant>();
        let (background_sender, background_receiver) = mpsc::channel::<RunnableVariant>();
        let background_receiver = Arc::new(Mutex::new(background_receiver));

        for ix in 0..background_thread_count() {
            let receiver = Arc::clone(&background_receiver);
            thread::Builder::new()
                .name(format!("gpui-bg-{ix}"))
                .spawn(move || loop {
                    let runnable = {
                        let guard = receiver.lock().unwrap();
                        guard.recv()
                    };
                    match runnable {
                        Ok(runnable) => {
                            runnable.run();
                        }
                        Err(_) => break,
                    }
                })
                .expect("gagal spawn thread background GPUI");
        }

        let timers = Arc::new(TimerQueue {
            state: Mutex::new((BinaryHeap::new(), 0)),
            condvar: Condvar::new(),
        });
        {
            let timers = Arc::clone(&timers);
            thread::Builder::new()
                .name("gpui-timer".to_string())
                .spawn(move || loop {
                    let runnable = {
                        let mut state = timers.state.lock().unwrap();
                        loop {
                            match state.0.peek() {
                                None => {
                                    state = timers.condvar.wait(state).unwrap();
                                }
                                Some(entry) => {
                                    let now = Instant::now();
                                    if entry.due <= now {
                                        break state.0.pop().unwrap().runnable;
                                    }
                                    let wait = entry.due - now;
                                    let (guard, _) =
                                        timers.condvar.wait_timeout(state, wait).unwrap();
                                    state = guard;
                                }
                            }
                        }
                    };
                    runnable.run();
                })
                .expect("gagal spawn thread timer GPUI");
        }

        Arc::new(Self {
            main_thread_id: thread::current().id(),
            main_sender,
            main_receiver: Mutex::new(main_receiver),
            background_sender,
            timers,
            waker: Mutex::new(None),
            main_work_pending: AtomicBool::new(false),
            frame_requested: AtomicBool::new(false),
        })
    }

    pub fn set_waker(&self, waker: android_activity::AndroidAppWaker) {
        *self.waker.lock().unwrap() = Some(waker);
    }

    /// Bangunkan event loop `android_main` (no-op sebelum waker dipasang).
    pub fn wake(&self) {
        if let Some(waker) = self.waker.lock().unwrap().as_ref() {
            waker.wake();
        }
    }

    /// Minta frame berikutnya + bangunkan event loop. Aman dipanggil
    /// reentrant dari dalam callback/update/render GPUI mana pun.
    pub fn request_frame(&self) {
        self.frame_requested.store(true, Ordering::SeqCst);
        self.wake();
    }

    pub fn frame_requested(&self) -> bool {
        self.frame_requested.load(Ordering::SeqCst)
    }

    pub fn clear_frame_request(&self) {
        self.frame_requested.store(false, Ordering::SeqCst);
    }

    pub fn has_main_work(&self) -> bool {
        self.main_work_pending.load(Ordering::SeqCst)
    }

    /// Pompa semua runnable foreground yang sudah antre. Hanya boleh
    /// dipanggil dari thread `android_main`. Mengembalikan jumlah yang jalan.
    pub fn drain_main_queue(&self) -> usize {
        debug_assert!(self.is_main_thread());
        let receiver = self.main_receiver.lock().unwrap();
        let mut ran = 0;
        // Ambil dulu semua yang antre agar lock tidak dipegang saat runnable
        // berjalan (runnable boleh dispatch lagi ke main thread).
        let mut batch = Vec::new();
        while let Ok(runnable) = receiver.try_recv() {
            batch.push(runnable);
        }
        drop(receiver);
        if batch.is_empty() {
            self.main_work_pending.store(false, Ordering::SeqCst);
            return 0;
        }
        for runnable in batch {
            // Per runnable, bukan per batch: satu tugas foreground yang
            // panic tidak boleh membatalkan tugas lain di antrean yang
            // sama. Panic-nya sendiri sudah dicatat panic hook.
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runnable.run()))
                .is_err()
            {
                crate::crash_log::write_line(
                    "panic tertangkap di satu tugas foreground; tugas lain tetap jalan",
                );
            }
            ran += 1;
        }
        // Runnable yang baru dispatch saat batch berjalan tetap terhitung
        // pending; event loop akan memompa lagi tanpa blokir.
        ran
    }
}

impl PlatformDispatcher for AndroidDispatcher {
    fn is_main_thread(&self) -> bool {
        thread::current().id() == self.main_thread_id
    }

    fn dispatch(&self, runnable: RunnableVariant, _priority: Priority) {
        // Prioritas background belum dibedakan (satu antrean FIFO). Catatan
        // M1: bila launcher terbukti butuh prioritas, pisah antrean per
        // Priority di sini.
        let _ = self.background_sender.send(runnable);
    }

    fn dispatch_on_main_thread(&self, runnable: RunnableVariant, _priority: Priority) {
        self.main_work_pending.store(true, Ordering::SeqCst);
        if self.main_sender.send(runnable).is_ok() {
            self.wake();
        }
    }

    fn dispatch_after(&self, duration: Duration, runnable: RunnableVariant) {
        let mut state = self.timers.state.lock().unwrap();
        let seq = state.1;
        state.1 += 1;
        state.0.push(TimerEntry {
            due: Instant::now() + duration,
            seq,
            runnable,
        });
        self.timers.condvar.notify_one();
    }

    fn spawn_realtime(&self, f: Box<dyn FnOnce() + Send>) {
        // Tanpa prioritas realtime sungguhan (butuh izin SCHED_FIFO yang
        // tidak dimiliki aplikasi biasa); thread khusus tetap dibuat.
        let _ = thread::Builder::new()
            .name("gpui-realtime".to_string())
            .spawn(f);
    }
}
