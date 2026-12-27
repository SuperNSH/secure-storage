use std::{
    cell::RefCell,
    collections::HashMap,
    ptr::NonNull,
    rc::Rc,
    sync::{
        Once,
        atomic::{AtomicU8, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use block2::RcBlock;
use nsh_core::prelude::{Owner, Spawned, spawn};
use objc2::{ClassType, MainThreadMarker, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
use objc2_ui_kit::{
    UIApplication, UIApplicationProtectedDataDidBecomeAvailable,
    UIApplicationProtectedDataWillBecomeUnavailable,
};
use tokio::sync::mpsc::unbounded_channel;

const UNKNOWN: u8 = 0;
const AVAILABLE: u8 = 1;
const UNAVAILABLE: u8 = 2;

static STATE: AtomicU8 = AtomicU8::new(UNKNOWN);
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Listening {
    listener: Rc<dyn Fn(bool)>,
    task: Option<Spawned<()>>,
}

thread_local! {
    static LISTENERS: RefCell<HashMap<u64, Listening>> = RefCell::new(HashMap::new());
}

fn state_of(available: bool) -> u8 {
    if available { AVAILABLE } else { UNAVAILABLE }
}

fn refresh(_main: MainThreadMarker) {
    // SAFETY: sharedApplication takes no arguments and returns nil in a process with no application.
    let app: Option<Retained<UIApplication>> =
        unsafe { msg_send![UIApplication::class(), sharedApplication] };
    if let Some(app) = app {
        STATE.store(state_of(app.isProtectedDataAvailable()), Ordering::SeqCst);
    }
}

fn observe(handler: impl Fn(bool) + Clone + 'static) -> Vec<Retained<AnyObject>> {
    let center = NSNotificationCenter::defaultCenter();
    let names = [
        // SAFETY: UIKit exports these names for the life of the process.
        (
            unsafe { UIApplicationProtectedDataDidBecomeAvailable },
            true,
        ),
        // SAFETY: as above.
        (
            unsafe { UIApplicationProtectedDataWillBecomeUnavailable },
            false,
        ),
    ];
    names
        .into_iter()
        .map(|(name, available)| {
            let handler = handler.clone();
            let block = RcBlock::new(move |_: NonNull<NSNotification>| handler(available));
            // SAFETY: the center copies the block and keeps it until the observer is removed.
            let observer = unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            };
            // SAFETY: an observer token is an Objective-C object.
            unsafe { Retained::cast_unchecked(observer) }
        })
        .collect()
}

fn watch() {
    static WATCHING: Once = Once::new();
    WATCHING.call_once(|| {
        for observer in observe(|available| STATE.store(state_of(available), Ordering::SeqCst)) {
            std::mem::forget(observer);
        }
    });
}

fn ask(limit: Duration) {
    if let Some(main) = MainThreadMarker::new() {
        refresh(main);
        return;
    }
    let (send, receive) = mpsc::channel();
    let block = RcBlock::new(move || {
        if let Some(main) = MainThreadMarker::new() {
            refresh(main);
        }
        let _ = send.send(());
    });
    // SAFETY: the queue copies the block, and the block only sends on a channel and reads UIKit on the main thread.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
    let _ = receive.recv_timeout(limit);
}

pub(super) fn is_available() -> bool {
    watch();
    if MainThreadMarker::new().is_some() || STATE.load(Ordering::SeqCst) == UNKNOWN {
        ask(Duration::from_secs(1));
    }
    STATE.load(Ordering::SeqCst) != UNAVAILABLE
}

pub(super) fn query() -> bool {
    watch();
    ask(Duration::from_secs(5));
    STATE.load(Ordering::SeqCst) != UNAVAILABLE
}

fn deliver(id: u64, available: bool) {
    let listener = LISTENERS.with_borrow(|all| all.get(&id).map(|one| one.listener.clone()));
    if let Some(listener) = listener {
        listener(available);
    }
}

pub(super) fn subscribe(listener: Rc<dyn Fn(bool)>) -> Box<dyn FnOnce()> {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let owner = thread::current().id();
    let (send, mut receive) = unbounded_channel::<bool>();
    LISTENERS.with_borrow_mut(|all| {
        all.insert(
            id,
            Listening {
                listener,
                task: None,
            },
        );
    });
    if MainThreadMarker::new().is_none() {
        let task = Owner::detached().run(|| {
            spawn(async move {
                while let Some(available) = receive.recv().await {
                    deliver(id, available);
                }
            })
        });
        LISTENERS.with_borrow_mut(|all| {
            if let Some(one) = all.get_mut(&id) {
                one.task = Some(task);
            }
        });
    }
    let observers = observe(move |available| {
        if thread::current().id() == owner {
            deliver(id, available);
        } else {
            let _ = send.send(available);
        }
    });
    Box::new(move || {
        let center = NSNotificationCenter::defaultCenter();
        for observer in observers {
            // SAFETY: the observer came from `addObserverForName` on this center and is removed once.
            unsafe { center.removeObserver(&observer) };
        }
        let gone = LISTENERS.with_borrow_mut(|all| all.remove(&id));
        if let Some(task) = gone.and_then(|one| one.task) {
            task.cancel();
        }
    })
}
