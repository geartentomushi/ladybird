/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, Weak};

mod alpha_row_index;
pub use alpha_row_index::AlphaRowIndex;

type AlphaRowIndexKey = (Option<u8>, bool);
type AlphaRowIndexCache = Mutex<AlphaRowIndexes>;

#[derive(Default)]
struct AlphaRowIndexes {
    present_alpha: Option<[u64; 4]>,
    indexes: HashMap<AlphaRowIndexKey, Weak<AlphaRowIndex>>,
    rejected: HashMap<AlphaRowIndexKey, usize>,
}

const INDEX_ALLOCATION_SIZE: usize = size_of::<AlphaRowIndex>() + 2 * size_of::<usize>();

impl AlphaRowIndexes {
    fn get_or_build(
        &mut self,
        key: AlphaRowIndexKey,
        budget: usize,
        shared_remaining: usize,
        build: impl FnOnce(usize) -> Option<AlphaRowIndex>,
    ) -> Option<(Arc<AlphaRowIndex>, bool)> {
        if let Some(index) = self.indexes.get(&key).and_then(Weak::upgrade) {
            return Some((index, false));
        }
        let mut live_bytes = 0_usize;
        self.indexes.retain(|_, weak| {
            let Some(index) = weak.upgrade() else {
                return false;
            };
            live_bytes = live_bytes.saturating_add(INDEX_ALLOCATION_SIZE + index.heap_size());
            true
        });
        let remaining = budget.saturating_sub(live_bytes).min(shared_remaining);
        if remaining < INDEX_ALLOCATION_SIZE {
            return None;
        }
        if shared_remaining == usize::MAX && self.rejected.get(&key).is_some_and(|&previous| remaining <= previous) {
            return None;
        }
        let Some(index) = build(remaining - INDEX_ALLOCATION_SIZE) else {
            if shared_remaining == usize::MAX {
                self.rejected.insert(key, remaining);
            }
            return None;
        };
        self.rejected.remove(&key);
        let index = Arc::new(index);
        self.indexes.insert(key, Arc::downgrade(&index));
        Some((index, true))
    }
}

unsafe extern "C" fn alpha_row_index_cache_size(cache: *const c_void) -> usize {
    // SAFETY: The decoded frame identity keeps the allocation alive during the callback.
    let cache = unsafe { &*cache.cast::<AlphaRowIndexCache>() }.lock().unwrap();
    let map_storage = cache.indexes.capacity() * (size_of::<(AlphaRowIndexKey, Weak<AlphaRowIndex>)>() + 1);
    let rejected_storage = cache.rejected.capacity() * (size_of::<(AlphaRowIndexKey, usize)>() + 1);
    let index_storage = cache.indexes.len() * INDEX_ALLOCATION_SIZE;
    let buffers = cache
        .indexes
        .values()
        .filter_map(Weak::upgrade)
        .map(|index| index.heap_size());
    buffers.fold(
        size_of::<AlphaRowIndexCache>() + map_storage + rejected_storage + index_storage,
        usize::saturating_add,
    )
}

unsafe extern "C" {
    fn ladybird_gfx_decoded_image_frame_retain(
        frame: *const c_void,
        out_snapshot: *mut FfiImageFrameSnapshot,
    ) -> *mut c_void;
    fn ladybird_gfx_decoded_image_frame_release(frame: *mut c_void);
    fn ladybird_gfx_decoded_image_frame_transposed_alpha(frame: *const c_void) -> *const u8;
    fn ladybird_gfx_decoded_image_frame_has_transposed_alpha(frame: *const c_void) -> bool;
    fn ladybird_gfx_decoded_image_frame_did_create_alpha_storage();
    fn ladybird_gfx_decoded_image_frame_alpha_row_index_cache(
        frame: *const c_void,
        create: extern "C" fn() -> *mut c_void,
        destroy: unsafe extern "C" fn(*mut c_void),
        size: unsafe extern "C" fn(*const c_void) -> usize,
    ) -> *mut c_void;
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiImageFrameSnapshot {
    pub id: u64,
    pub width: i32,
    pub height: i32,
    pub natural_width: i32,
    pub natural_height: i32,
    pub image_id: u64,
    pub bitmap_format_value: i32,
    pub alpha_type_value: i32,
    pub pixels: *const u8,
    pub pitch: usize,
}

impl Default for FfiImageFrameSnapshot {
    fn default() -> Self {
        Self {
            id: 0,
            width: 0,
            height: 0,
            natural_width: 0,
            natural_height: 0,
            image_id: 0,
            bitmap_format_value: 0,
            alpha_type_value: 0,
            pixels: std::ptr::null(),
            pitch: 0,
        }
    }
}

const BYTES_PER_PIXEL: usize = 4;
const BITMAP_FORMAT_VALUE_OF_BGRX8888: i32 = 1;
const BITMAP_FORMAT_VALUE_OF_BGRA8888: i32 = 2;
const BITMAP_FORMAT_VALUE_OF_RGBX8888: i32 = 3;
const BITMAP_FORMAT_VALUE_OF_RGBA8888: i32 = 4;
const ALPHA_TYPE_VALUE_OF_UNPREMULTIPLIED: i32 = 1;

fn alpha_runs(
    pixels: &[u8],
    rows: usize,
    columns: usize,
    row_stride: usize,
    column_stride: usize,
    minimum_alpha: u8,
    mut visit: impl FnMut(usize, std::ops::Range<usize>) -> bool,
) {
    for y in 0..rows {
        let mut start = None;
        for x in 0..columns {
            if pixels[y * row_stride + x * column_stride] >= minimum_alpha {
                start.get_or_insert(x);
            } else if let Some(start) = start.take()
                && !visit(y, start..x)
            {
                return;
            }
        }
        if let Some(start) = start
            && !visit(y, start..columns)
        {
            return;
        }
    }
}

fn minimum_alpha(threshold: f64, has_alpha: bool) -> Option<u8> {
    (0..=u8::MAX)
        .find(|&alpha| f64::from(alpha) / 255.0 > threshold)
        .map(|alpha| if has_alpha { alpha } else { 0 })
}

fn present_alpha_values(pixels: &[u8], width: usize, pitch: usize) -> [u64; 4] {
    let mut present = [0; 4];
    for row in pixels.chunks_exact(pitch) {
        for pixel in row[..width * BYTES_PER_PIXEL].as_chunks::<BYTES_PER_PIXEL>().0 {
            let alpha = usize::from(pixel[3]);
            present[alpha / 64] |= 1 << (alpha % 64);
        }
    }
    present
}

fn canonical_alpha_cutoff(cutoff: u8, present: &[u64; 4]) -> Option<u8> {
    (cutoff..=u8::MAX).find(|&alpha| present[usize::from(alpha) / 64] & (1 << (alpha % 64)) != 0)
}

#[derive(Clone, Copy, Debug)]
pub struct ImageAlphaLevels([u64; 4]);

impl ImageAlphaLevels {
    pub fn canonical_cutoff(self, threshold: f64) -> Option<u8> {
        minimum_alpha(threshold, true).and_then(|cutoff| canonical_alpha_cutoff(cutoff, &self.0))
    }
}

struct ImageFrameEntry {
    snapshot: FfiImageFrameSnapshot,
    raw: NonNull<c_void>,
}

// SAFETY: The entry owns an immutable Gfx::DecodedImageFrame copy. The shared
// memory or IOSurface of its pixels is atomically reference counted, and
// neither the frame nor its color space is mutated while the entry is live.
unsafe impl Send for ImageFrameEntry {}
// SAFETY: See the Send implementation above.
unsafe impl Sync for ImageFrameEntry {}

impl Drop for ImageFrameEntry {
    fn drop(&mut self) {
        // SAFETY: ImageFrameHandle::retain took the copy this releases.
        unsafe { ladybird_gfx_decoded_image_frame_release(self.raw.as_ptr()) };
    }
}

#[derive(Clone)]
pub struct ImageFrameHandle(Arc<ImageFrameEntry>);

impl ImageFrameHandle {
    /// # Safety
    ///
    /// `frame` must point to a live `Gfx::DecodedImageFrame`.
    pub unsafe fn retain(frame: *const c_void) -> Self {
        let mut snapshot = FfiImageFrameSnapshot::default();
        // SAFETY: The caller guarantees the frame is live, and the out-pointer
        // addresses a local. The returned copy is owned by the entry.
        let raw = unsafe { ladybird_gfx_decoded_image_frame_retain(frame, &raw mut snapshot) };
        let raw = NonNull::new(raw).expect("Gfx::DecodedImageFrame copy must not be null");
        Self(Arc::new(ImageFrameEntry { snapshot, raw }))
    }

    /// Takes over a frame that C++ allocated with `new` to hand it over, as when it decodes one for Rust.
    ///
    /// # Safety
    ///
    /// `frame` must point to a live `Gfx::DecodedImageFrame` that C++ allocated with `new`, which nothing uses after
    /// this.
    pub unsafe fn adopt(frame: *mut c_void) -> Self {
        // SAFETY: The caller passes a live frame.
        let handle = unsafe { Self::retain(frame) };
        // SAFETY: The caller hands the frame over, and the handle holds a copy of it.
        unsafe { ladybird_gfx_decoded_image_frame_release(frame) };
        handle
    }

    #[inline]
    pub fn id(&self) -> u64 {
        self.0.snapshot.id
    }

    #[inline]
    pub fn width(&self) -> i32 {
        self.0.snapshot.width
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.0.snapshot.height
    }

    /// The size of the image in its own pixels, of which the frame may hold a reduction.
    #[inline]
    pub fn natural_size(&self) -> (i32, i32) {
        (self.0.snapshot.natural_width, self.0.snapshot.natural_height)
    }

    /// An id that the image's frames at every size share, or none for an image that is only decoded at one size.
    #[inline]
    pub fn image_id(&self) -> Option<std::num::NonZeroU64> {
        std::num::NonZeroU64::new(self.0.snapshot.image_id)
    }

    #[inline]
    pub fn bitmap_format_value(&self) -> i32 {
        self.0.snapshot.bitmap_format_value
    }

    #[inline]
    pub fn alpha_type_value(&self) -> i32 {
        self.0.snapshot.alpha_type_value
    }

    #[inline]
    pub fn has_unpremultiplied_rgba8888_pixels(&self) -> bool {
        self.bitmap_format_value() == BITMAP_FORMAT_VALUE_OF_RGBA8888
            && self.alpha_type_value() == ALPHA_TYPE_VALUE_OF_UNPREMULTIPLIED
    }

    /// The bytes between the starts of two rows, which can be more than the rows hold.
    #[inline]
    pub fn pitch(&self) -> usize {
        self.0.snapshot.pitch
    }

    #[inline]
    pub fn minimum_pitch(&self) -> usize {
        usize::try_from(self.width()).expect("a frame has a width") * BYTES_PER_PIXEL
    }

    #[inline]
    pub fn size_in_bytes(&self) -> usize {
        self.pitch() * usize::try_from(self.height()).expect("a frame has a height")
    }

    /// The first of `size_in_bytes()` bytes of pixels, in rows `pitch()` bytes apart, which the handle keeps mapped.
    #[inline]
    pub fn pixels(&self) -> NonNull<u8> {
        NonNull::new(self.0.snapshot.pixels.cast_mut()).expect("a frame has pixels")
    }

    /// Visits maximal runs along pixel rows (or columns when transposed) whose alpha exceeds `threshold`.
    pub fn for_each_alpha_run(
        &self,
        threshold: f64,
        transpose: bool,
        mut visit: impl FnMut(usize, std::ops::Range<usize>),
    ) {
        self.for_each_alpha_run_with_cutoff(self.alpha_cutoff(threshold), transpose, |row, run| {
            visit(row, run);
            true
        });
    }

    fn alpha_cutoff(&self, threshold: f64) -> Option<u8> {
        let has_alpha = match self.bitmap_format_value() {
            BITMAP_FORMAT_VALUE_OF_BGRA8888 | BITMAP_FORMAT_VALUE_OF_RGBA8888 => true,
            BITMAP_FORMAT_VALUE_OF_BGRX8888 | BITMAP_FORMAT_VALUE_OF_RGBX8888 => false,
            _ => unreachable!("a decoded frame has a valid bitmap format"),
        };
        minimum_alpha(threshold, has_alpha)
    }

    fn for_each_alpha_run_with_cutoff(
        &self,
        minimum_alpha: Option<u8>,
        transpose: bool,
        mut visit: impl FnMut(usize, std::ops::Range<usize>) -> bool,
    ) {
        let width = usize::try_from(self.width()).expect("a frame has a width");
        let height = usize::try_from(self.height()).expect("a frame has a height");
        if width == 0 || height == 0 {
            return;
        }
        let Some(minimum_alpha) = minimum_alpha else {
            return;
        };
        if minimum_alpha == 0 {
            let (rows, columns) = if transpose { (width, height) } else { (height, width) };
            for row in 0..rows {
                if !visit(row, 0..columns) {
                    return;
                }
            }
            return;
        }
        if transpose {
            // SAFETY: The retained frame keeps its shared, immutable alpha plane alive.
            let alpha = unsafe {
                ak::slice_from_raw_parts(
                    ladybird_gfx_decoded_image_frame_transposed_alpha(self.as_raw()),
                    width * height,
                )
            };
            alpha_runs(alpha, width, height, height, 1, minimum_alpha, visit);
        } else {
            // SAFETY: The frame holds this immutable pixel storage for the duration of the visit.
            let bytes = unsafe { ak::slice_from_raw_parts(self.pixels().as_ptr(), self.size_in_bytes()) };
            alpha_runs(
                &bytes[3..],
                height,
                width,
                self.pitch(),
                BYTES_PER_PIXEL,
                minimum_alpha,
                visit,
            );
        }
    }

    pub fn alpha_row_index(&self, threshold: f64, transpose: bool) -> Option<Arc<AlphaRowIndex>> {
        self.alpha_row_index_with_budget(threshold, transpose, usize::MAX)
    }

    pub fn alpha_row_index_with_budget(
        &self,
        threshold: f64,
        transpose: bool,
        maximum_index_bytes: usize,
    ) -> Option<Arc<AlphaRowIndex>> {
        self.alpha_row_index_with_limits(threshold, transpose, maximum_index_bytes, None)
    }

    pub fn alpha_row_index_for_svg(
        &self,
        threshold: f64,
        transpose: bool,
        remaining: usize,
        levels: ImageAlphaLevels,
    ) -> Option<Arc<AlphaRowIndex>> {
        self.alpha_row_index_with_limits(threshold, transpose, remaining, Some(levels))
    }

    pub fn alpha_levels(&self) -> ImageAlphaLevels {
        // SAFETY: The frame retains this immutable pixel storage for the duration of the scan.
        let pixels = unsafe { ak::slice_from_raw_parts(self.pixels().as_ptr(), self.size_in_bytes()) };
        ImageAlphaLevels(present_alpha_values(pixels, self.width() as usize, self.pitch()))
    }

    pub fn has_transposed_alpha(&self) -> bool {
        // SAFETY: The handle retains the decoded frame.
        unsafe { ladybird_gfx_decoded_image_frame_has_transposed_alpha(self.as_raw()) }
    }

    fn alpha_row_index_with_limits(
        &self,
        threshold: f64,
        transpose: bool,
        maximum_index_bytes: usize,
        levels: Option<ImageAlphaLevels>,
    ) -> Option<Arc<AlphaRowIndex>> {
        extern "C" fn create() -> *mut c_void {
            Box::into_raw(Box::<AlphaRowIndexCache>::default()).cast()
        }
        unsafe extern "C" fn destroy(cache: *mut c_void) {
            // SAFETY: The decoded frame identity owns the allocation returned by create.
            drop(unsafe { Box::from_raw(cache.cast::<AlphaRowIndexCache>()) });
        }
        // SAFETY: The retained frame keeps its identity and its cache alive until this call returns.
        let cache = unsafe {
            &*ladybird_gfx_decoded_image_frame_alpha_row_index_cache(
                self.as_raw(),
                create,
                destroy,
                alpha_row_index_cache_size,
            )
            .cast::<AlphaRowIndexCache>()
        };
        let mut cache = cache.lock().unwrap();
        let cutoff = self.alpha_cutoff(threshold).and_then(|cutoff| {
            if cutoff == 0 {
                return Some(cutoff);
            }
            let present = cache
                .present_alpha
                .get_or_insert_with(|| levels.unwrap_or_else(|| self.alpha_levels()).0);
            canonical_alpha_cutoff(cutoff, present)
        });
        let (rows, columns) = if transpose {
            (self.width(), self.height())
        } else {
            (self.height(), self.width())
        };
        let budget = (self.width() as usize * self.height() as usize)
            .saturating_mul(2)
            .max(4096);
        let (index, created) = cache.get_or_build((cutoff, transpose), budget, maximum_index_bytes, |remaining| {
            AlphaRowIndex::new_bounded(rows as usize, columns as u32, remaining, |visit| {
                self.for_each_alpha_run_with_cutoff(cutoff, transpose, visit);
            })
        })?;
        drop(cache);
        if created {
            // SAFETY: The host notification has no arguments and does not retain Rust storage.
            unsafe { ladybird_gfx_decoded_image_frame_did_create_alpha_storage() };
        }
        Some(index)
    }

    #[inline]
    pub fn as_raw(&self) -> *const c_void {
        self.0.raw.as_ptr()
    }

    /// A copy of the frame that C++ allocates with `new` and takes over: the opposite of `adopt`.
    pub fn hand_over_copy(&self) -> *mut c_void {
        let mut snapshot_of_the_copy = self.0.snapshot;
        // SAFETY: The handle keeps the frame live, and the out-pointer addresses a local.
        unsafe { ladybird_gfx_decoded_image_frame_retain(self.as_raw(), &raw mut snapshot_of_the_copy) }
    }
}

impl PartialEq for ImageFrameHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Eq for ImageFrameHandle {}

impl std::fmt::Debug for ImageFrameHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ImageFrameHandle")
            .field("id", &self.id())
            .field("width", &self.width())
            .field("height", &self.height())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_row_index_accounting_tracks_live_buffers() {
        let cache = AlphaRowIndexCache::default();
        let cache_size = || {
            // SAFETY: The cache is alive during the callback.
            unsafe { alpha_row_index_cache_size((&raw const cache).cast()) }
        };
        let index = Arc::new(AlphaRowIndex::new(2, 4, |visit| {
            visit(0, 0..2);
            visit(1, 3..4);
        }));
        let bytes = index.heap_size();
        cache
            .lock()
            .unwrap()
            .indexes
            .insert((Some(1), false), Arc::downgrade(&index));
        let live = cache_size();
        let shared = Arc::clone(&index);
        drop(index);
        assert_eq!(cache_size(), live);
        drop(shared);
        assert_eq!(cache_size(), live - bytes);
    }

    #[test]
    fn equivalent_alpha_thresholds_share_the_same_index() {
        let mut pixels = [0; 24];
        pixels[3] = 100;
        pixels[7] = 200;
        pixels[11] = 150;
        pixels[15] = 100;
        pixels[19] = 200;
        pixels[23] = 150;
        let present = present_alpha_values(&pixels, 2, 12);
        let mut indexes = AlphaRowIndexes::default();
        let key = |cutoff| (canonical_alpha_cutoff(cutoff, &present), false);
        assert_eq!(key(101), (Some(200), false));
        assert_eq!(key(201), (None, false));
        let (first, _) = indexes
            .get_or_build(key(101), 4096, usize::MAX, |remaining| {
                AlphaRowIndex::new_bounded(2, 2, remaining, |visit| {
                    visit(0, 1..2);
                })
            })
            .unwrap();
        let (second, created) = indexes.get_or_build(key(200), 4096, 0, |_| unreachable!()).unwrap();
        assert!(!created);
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn alpha_row_index_budget_rejects_a_second_live_index_across_axes() {
        let mut indexes = AlphaRowIndexes::default();
        let build = |remaining| {
            AlphaRowIndex::new_bounded(2, 4, remaining, |visit| {
                visit(0, 0..2);
            })
        };
        let bytes = build(usize::MAX).unwrap().heap_size() + INDEX_ALLOCATION_SIZE;
        let (first, _) = indexes
            .get_or_build((Some(1), false), bytes, usize::MAX, build)
            .unwrap();
        assert!(
            indexes
                .get_or_build((Some(2), true), bytes, usize::MAX, |_| unreachable!())
                .is_none()
        );
        drop(first);
        assert!(
            indexes
                .get_or_build((Some(2), true), bytes, usize::MAX, build)
                .is_some()
        );
        assert_eq!(indexes.indexes.len(), 1);
    }

    #[test]
    fn shared_remaining_budget_is_not_charged_for_the_first_index_twice() {
        let mut indexes = AlphaRowIndexes::default();
        let build = |remaining| {
            AlphaRowIndex::new_bounded(2, 4, remaining, |visit| {
                visit(0, 0..2);
            })
        };
        let bytes = build(usize::MAX).unwrap().heap_size() + INDEX_ALLOCATION_SIZE;
        let (first, _) = indexes.get_or_build((Some(1), false), 2 * bytes, bytes, build).unwrap();
        assert!(indexes.get_or_build((Some(2), true), 2 * bytes, bytes, build).is_some());
        assert_eq!(Arc::strong_count(&first), 1);
    }

    #[test]
    fn over_budget_alpha_scan_stops_and_is_not_retried_at_the_same_budget() {
        let mut indexes = AlphaRowIndexes::default();
        let mut builds = 0;
        let mut runs_visited = 0;
        let mut build = |remaining| {
            builds += 1;
            AlphaRowIndex::new_bounded(64, 8, remaining, |visit| {
                alpha_runs(&[255; 512], 64, 8, 8, 1, 1, |row, run| {
                    runs_visited += 1;
                    visit(row, run)
                });
            })
        };
        for _ in 0..1000 {
            assert!(
                indexes
                    .get_or_build((Some(1), true), INDEX_ALLOCATION_SIZE + 1, usize::MAX, &mut build)
                    .is_none()
            );
        }
        assert_eq!(builds, 1);
        assert_eq!(runs_visited, 2);
    }

    #[test]
    fn alpha_runs_use_strict_threshold_and_ignore_row_padding() {
        let mut pixels = [255; 48];
        for (index, alpha) in [127, 128, 129, 255].into_iter().enumerate() {
            pixels[index * 4 + 3] = alpha;
        }
        for (index, alpha) in [255, 0, 255, 0].into_iter().enumerate() {
            pixels[24 + index * 4 + 3] = alpha;
        }
        let mut runs = Vec::new();
        let minimum = minimum_alpha(128.0 / 255.0, true).unwrap();
        assert_eq!(minimum, 129);
        alpha_runs(&pixels[3..], 2, 4, 24, 4, minimum, |row, run| {
            runs.push((row, run));
            true
        });
        assert_eq!(runs, [(0, 2..4), (1, 0..1), (1, 2..3)]);
        runs.clear();
        let alpha = [127, 255, 128, 0, 129, 255, 255, 0];
        alpha_runs(&alpha, 4, 2, 2, 1, minimum, |column, run| {
            runs.push((column, run));
            true
        });
        assert_eq!(runs, [(0, 1..2), (2, 0..2), (3, 0..1)]);
    }

    #[test]
    fn alpha_runs_treat_x_formats_as_opaque() {
        assert_eq!(minimum_alpha(0.99, false), Some(0));
        assert_eq!(minimum_alpha(1.0, false), None);
        alpha_runs(&[0; 4], 2, 2, 2, 1, minimum_alpha(0.0, true).unwrap(), |_, _| {
            panic!("transparent pixels do not exceed 0")
        });
    }
}
