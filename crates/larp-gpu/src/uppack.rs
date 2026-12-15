//! Copies of uploaded buffer objects (`crate::shadow` `uploaded_copy`)
//! packed into small heaps, with `LARP_PACK_UPLOADED=1`; off, each is a
//! committed buffer of its own, as before.
//!
//! Most such copies are 64 or 128 KiB, and this driver gives a committed
//! resource of 64 KiB or more a multiple of 256 KiB (`crate::hostmem`'s
//! rounded counts): a 64 KiB copy takes 256. Here a copy is placed in a heap
//! of [`HEAP`] bytes, one after another on 64 KiB.
//!
//! **Zeroed.** A copy of title memory must start zeroed, as a committed
//! buffer does (`crate::heaps` module comment). A heap is zeroed when it is
//! made, and a range of it is handed out once only: a copy let go leaves
//! its range unused until the heap goes. So every copy starts on bytes no
//! resource held before.
//!
//! **Lifetime.** Each copy holds its heap (private data the host releases
//! when it destroys the buffer), so a heap goes with the last copy in it,
//! after the card is done with that copy. A heap is [`HEAP`] bytes, what a
//! committed copy of 64 KiB takes on this driver, so a heap one long-lived
//! copy keeps costs no more than that copy did committed.
//!
//! **Fallback.** A size this does not pack, a heap or placement the host
//! refuses, or private data refused: the caller commits as before,
//! counted.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, ID3D12Heap,
    ID3D12Resource,
};
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// A heap's bytes: what this driver gives a committed resource of 64 KiB.
const HEAP: u64 = 256 << 10;
/// A buffer's placement alignment.
const ALIGN: u64 = 64 << 10;

/// Copies packed and alive, their bytes, the bytes of heaps alive, copies
/// committed instead (fallbacks of an enabled run).
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Whether uploaded copies are packed (on by default; `LARP_PACK_UPLOADED=0` commits each).
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var_os("LARP_PACK_UPLOADED").is_some_and(|v| v == "0");
        if on {
            tracing::info!(
                "uploaded copies: packed in zeroed heaps of {} KiB, each range used once (LARP_PACK_UPLOADED)",
                HEAP >> 10
            );
        }
        on
    })
}

/// Where a copy of `size` bytes goes in a heap whose next unused offset is
/// `next`: the offset, and the next unused one after it. `None` if it does
/// not fit, or `size` is not a multiple of [`ALIGN`] under [`HEAP`] (a
/// copy of [`HEAP`] or more gains nothing).
fn fit(next: u64, size: u64) -> Option<(u64, u64)> {
    if size == 0 || !size.is_multiple_of(ALIGN) || size >= HEAP || !next.is_multiple_of(ALIGN) {
        return None;
    }
    let end = next.checked_add(size)?;
    (end <= HEAP).then_some((next, end))
}

/// A heap's share of the backing count, given back when the heap goes.
struct Book<H> {
    heap: H,
}

impl<H> Drop for Book<H> {
    fn drop(&mut self) {
        COUNT[2].fetch_sub(HEAP, Relaxed);
    }
}

/// The heap placed in now and its next unused offset.
struct Now<H> {
    book: Arc<Book<H>>,
    next: u64,
}

/// Reserves a range of `size` in `now`'s heap, if it fits.
fn reserve<H>(now: &mut Option<Now<H>>, size: u64) -> Option<(Arc<Book<H>>, u64)> {
    let n = now.as_mut()?;
    let (at, end) = fit(n.next, size)?;
    n.next = end;
    Some((n.book.clone(), at))
}

/// A range never handed out before, of a heap made by `make` where the one
/// placed in now has no room. The heap is made with no lock held; a heap
/// another thread installed meanwhile is tried first, and otherwise the
/// new one replaces it (the copies in the old one hold it).
fn take<H>(now: &Mutex<Option<Now<H>>>, size: u64, make: impl FnOnce() -> Option<H>) -> Option<(Arc<Book<H>>, u64)> {
    fit(0, size)?;
    let lock = || now.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = reserve(&mut lock(), size) {
        return Some(r);
    }
    let heap = make()?;
    COUNT[2].fetch_add(HEAP, Relaxed);
    let book = Arc::new(Book { heap });
    let mut now = lock();
    if let Some(r) = reserve(&mut now, size) {
        // `book` goes here: its heap was never used.
        return Some(r);
    }
    let (at, next) = fit(0, size)?;
    let old = now.replace(Now { book: book.clone(), next });
    drop(now);
    drop(old);
    Some((book, at))
}

static NOW: Mutex<Option<Now<ID3D12Heap>>> = Mutex::new(None);

/// A copy of `size` bytes placed in a zeroed range of a heap of the pack's,
/// holding the heap; `None` for the caller to commit one (counted as a
/// fallback when packing is on and the size is one it packs).
pub(crate) fn copy(size: u64) -> Option<ID3D12Resource> {
    if !enabled() || fit(0, size).is_none() {
        return None;
    }
    let placed = place(size);
    if placed.is_none() {
        COUNT[3].fetch_add(1, Relaxed);
    }
    placed
}

fn place(size: u64) -> Option<ID3D12Resource> {
    let host = crate::host::host()?;
    let (book, at) = take(&NOW, size, || make(host))?;
    let buffer = host.uav_buffer_from(&book.heap, at, size)?;
    let holder = Box::into_raw(Box::new(Holder { methods: &METHODS, refs: AtomicU32::new(1), _book: book, bytes: size }));
    COUNT[0].fetch_add(1, Relaxed);
    COUNT[1].fetch_add(size, Relaxed);
    // SAFETY: a COM object of ours, its first field its method table; the
    // `IUnknown` made here owns the reference it was made with.
    let holder = unsafe { IUnknown::from_raw(holder.cast()) };
    // SAFETY: a plain call on a live buffer; the host takes a reference of
    // its own, and so of the heap, and releases it when it destroys the
    // buffer. Refused, `holder` goes here and `buffer` with this call.
    unsafe { buffer.SetPrivateDataInterface(&KEY, &holder) }.ok()?;
    Some(buffer)
}

fn make(host: &crate::host::Host) -> Option<ID3D12Heap> {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
        Alignment: 0,
        // Not D3D12_HEAP_FLAG_CREATE_NOT_ZEROED: the heap starts zeroed.
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(error = ?made.err(), "uploaded copies: no heap to pack them in: committed (said once)"));
        return None;
    };
    crate::made::at("heap of uploaded copies", HEAP);
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    crate::host::name(&heap, || "uploaded copies, packed".to_owned());
    Some(heap)
}

/// For the card's line: copies packed and alive, their bytes, the bytes of
/// the heaps that hold them, copies committed instead; `None` when off.
pub(crate) fn counts() -> Option<[u64; 4]> {
    enabled().then(|| COUNT.each_ref().map(|c| c.load(Relaxed)))
}

/// A packed copy's hold of its heap: private data of the buffer, a minimal
/// COM object (its first field the table of `IUnknown`'s three methods)
/// whose last release, as the host destroys the buffer, takes the copy out
/// of the counts and lets the heap go.
#[repr(C)]
struct Holder {
    methods: &'static Methods,
    refs: AtomicU32,
    _book: Arc<Book<ID3D12Heap>>,
    bytes: u64,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Holder::query, add_ref: Holder::add_ref, release: Holder::release };

/// The key of a [`Holder`] in a buffer's private data.
const KEY: GUID = GUID::from_u128(0x6a1d_93e4_27bf_4c05_8e3a_d14c_59f2_0b87);

impl Holder {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: the caller's pointers; `this` is a live `Holder`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Holder::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: a live `Holder`.
        unsafe { &*this.cast::<Holder>() }.refs.fetch_add(1, Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: a live `Holder`.
        let left = unsafe { &*this.cast::<Holder>() }.refs.fetch_sub(1, std::sync::atomic::Ordering::AcqRel) - 1;
        if left == 0 {
            // SAFETY: the last reference: made by `Box::into_raw` in `place`.
            let holder = unsafe { Box::from_raw(this.cast::<Holder>()) };
            COUNT[0].fetch_sub(1, Relaxed);
            COUNT[1].fetch_sub(holder.bytes, Relaxed);
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sizes_under_a_heap_on_64_kib_are_packed() {
        assert_eq!(fit(0, ALIGN), Some((0, ALIGN)));
        assert_eq!(fit(0, 2 * ALIGN), Some((0, 2 * ALIGN)));
        assert_eq!(fit(0, 3 * ALIGN), Some((0, 3 * ALIGN)));
        assert_eq!(fit(0, HEAP), None);
        assert_eq!(fit(0, 0), None);
        assert_eq!(fit(0, ALIGN + 1), None);
        assert_eq!(fit(1, ALIGN), None);
        assert_eq!(fit(3 * ALIGN, ALIGN), Some((3 * ALIGN, HEAP)));
        assert_eq!(fit(3 * ALIGN, 2 * ALIGN), None);
        assert_eq!(fit(HEAP, ALIGN), None);
    }

    /// No range is handed out twice, and a heap goes once its copies and its
    /// turn as the one placed in are over.
    #[test]
    fn ranges_are_handed_out_once_and_heaps_go_with_their_copies() {
        let now: Mutex<Option<Now<u32>>> = Mutex::new(None);
        let mut made = 0u32;
        let mut seen = std::collections::BTreeSet::new();
        let mut kept = Vec::new();
        for size in [1, 2, 1, 3, 1, 1, 2, 2, 3, 1].map(|n| n * ALIGN) {
            let (book, at) = take(&now, size, || {
                made += 1;
                Some(made)
            })
            .unwrap();
            for page in (at..at + size).step_by(ALIGN as usize) {
                assert!(seen.insert((book.heap, page)), "heap {} page {page} twice", book.heap);
            }
            kept.push(book);
        }
        assert_eq!(made, 5);
        let weak = Arc::downgrade(&kept[0]);
        kept.clear();
        // The first heap is not the one placed in now: it went with its copies.
        assert!(weak.upgrade().is_none());
        assert!(take(&now, HEAP, || unreachable!()).is_none());
        assert!(now.lock().unwrap().is_some());
    }
}
