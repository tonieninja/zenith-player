// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! Module for a renderer proxy that tries to render only the parts of the tree that have changed.
//!
//! This is the way the partial renderer work:
//!
//! 1. [`PartialRenderer::compute_dirty_regions`] will go over the items and try to compute the region that needs to be repainted.
//!    If either the bounding box has changed, or the PropertyTracker that tracks the rendering properties is dirty, then the
//!    region is marked dirty.
//!    That pass also register dependencies on every geometry, and on the non-dirty property trackers.
//! 2. The Renderer calls [`PartialRenderer::filter_item`] For most items.
//!    This assume that the cached geometry was requested in the previous step. So it will not register new dependencies.
//! 3. Then the renderer calls the rendering function for each item that needs to be rendered.
//!    This register dependencies only on the rendering tracker.
//!

use crate::Coord;
use crate::item_rendering::{
    ItemRenderer, ItemRendererFeatures, RenderBorderRectangle, RenderImage, RenderRectangle,
    RenderText,
};
use crate::item_tree::{ItemTreeRc, ItemTreeWeak, ItemVisitorResult, tree_key, trees_above};
#[cfg(feature = "path")]
use crate::items::Path;
use crate::items::{
    BackdropBlur, BoxShadow, Clip, Flickable, ItemRc, ItemRef, Layer, Opacity, RenderingResult, TextInput,
};
use crate::lengths::{
    ItemTransform, LogicalBorderRadius, LogicalPoint, LogicalPx, LogicalRect, LogicalSize,
    LogicalVector, ScaleFactor,
};
use crate::properties::PropertyTracker;
use crate::window::WindowAdapter;
use alloc::boxed::Box;
use alloc::rc::Rc;
use core::cell::{Cell, RefCell};
use core::pin::Pin;

/// This structure must be present in items that are Rendered and contains information.
/// Used by the backend.
#[derive(Default, Debug)]
#[repr(C)]
pub struct CachedRenderingData {
    /// Used and modified by the backend, should be initialized to 0 by the user code
    pub(crate) cache_index: Cell<usize>,
    /// Used and modified by the backend, should be initialized to 0 by the user code.
    /// The backend compares this generation against the one of the cache to verify
    /// the validity of the cache_index field.
    pub(crate) cache_generation: Cell<usize>,
}

impl CachedRenderingData {
    /// This function can be used to remove an entry from the rendering cache for a given item, if it
    /// exists, i.e. if any data was ever cached. This is typically called by the graphics backend's
    /// implementation of the release_item_graphics_cache function.
    fn release(
        &self,
        cache: &mut PartialRendererCache,
    ) -> Option<CachedItemBoundingBoxAndTransform> {
        if self.cache_generation.get() == cache.generation() {
            let index = self.cache_index.get();
            self.cache_generation.set(0);
            Some(cache.remove(index).data)
        } else {
            None
        }
    }

    /// Return the value if it is in the cache
    fn get_entry<'a>(
        &self,
        cache: &'a mut PartialRendererCache,
    ) -> Option<&'a mut PartialRenderingCachedData> {
        let index = self.cache_index.get();
        if self.cache_generation.get() == cache.generation() { cache.get_mut(index) } else { None }
    }
}

/// After rendering an item, we cache the geometry and the transform it applies to
/// children.
///
/// `sibling_index` (the item's rank among all its z-ordered siblings when it was last
/// visited; compared in `compute_dirty_regions` against the rank counted over the items
/// that already had a cache entry, so appearing siblings don't shift it) is a `u16` stored
/// in each variant, so it fits the enum's padding without growing the cache entry on 32- or
/// 64-bit. It is excluded from geometry comparisons.
#[derive(Clone)]
pub enum CachedItemBoundingBoxAndTransform {
    /// A regular item with a translation
    RegularItem {
        /// The item's bounding rect relative to its parent.
        bounding_rect: LogicalRect,
        /// The item's offset relative to its parent.
        offset: LogicalVector,
        sibling_index: u16,
    },
    /// An item such as Rotate that defines an additional transformation
    ItemWithTransform {
        /// The item's bounding rect relative to its parent.
        bounding_rect: LogicalRect,
        /// The item's transform to apply to children.
        transform: Box<ItemTransform>,
        sibling_index: u16,
    },
    /// A clip item.
    ClipItem {
        /// The item's geometry relative to its parent.
        geometry: LogicalRect,
        sibling_index: u16,
    },
}

impl CachedItemBoundingBoxAndTransform {
    fn bounding_rect(&self) -> &LogicalRect {
        match self {
            CachedItemBoundingBoxAndTransform::RegularItem { bounding_rect, .. } => bounding_rect,
            CachedItemBoundingBoxAndTransform::ItemWithTransform { bounding_rect, .. } => {
                bounding_rect
            }
            CachedItemBoundingBoxAndTransform::ClipItem { geometry, .. } => geometry,
        }
    }

    fn transform(&self) -> ItemTransform {
        match self {
            CachedItemBoundingBoxAndTransform::RegularItem { offset, .. } => {
                ItemTransform::translation(offset.x as f32, offset.y as f32)
            }
            CachedItemBoundingBoxAndTransform::ItemWithTransform { transform, .. } => **transform,
            CachedItemBoundingBoxAndTransform::ClipItem { geometry, .. } => {
                ItemTransform::translation(geometry.origin.x as f32, geometry.origin.y as f32)
            }
        }
    }

    fn sibling_index(&mut self) -> &mut u16 {
        match self {
            CachedItemBoundingBoxAndTransform::RegularItem { sibling_index, .. }
            | CachedItemBoundingBoxAndTransform::ItemWithTransform { sibling_index, .. }
            | CachedItemBoundingBoxAndTransform::ClipItem { sibling_index, .. } => sibling_index,
        }
    }

    /// Compare the geometry (bounding rect, transform, clip), ignoring `sibling_index`.
    fn same_geometry(&self, other: &Self) -> bool {
        use CachedItemBoundingBoxAndTransform::*;
        match (self, other) {
            (
                RegularItem { bounding_rect: a, offset: oa, .. },
                RegularItem { bounding_rect: b, offset: ob, .. },
            ) => a == b && oa == ob,
            (
                ItemWithTransform { bounding_rect: a, transform: ta, .. },
                ItemWithTransform { bounding_rect: b, transform: tb, .. },
            ) => a == b && ta == tb,
            (ClipItem { geometry: a, .. }, ClipItem { geometry: b, .. }) => a == b,
            _ => false,
        }
    }

    fn new<T: ItemRendererFeatures>(
        item_rc: &ItemRc,
        window_adapter: &Rc<dyn WindowAdapter>,
        sibling_index: u16,
    ) -> Self {
        let geometry = item_rc.geometry();

        if item_rc.borrow().as_ref().clips_children() {
            return Self::ClipItem { geometry, sibling_index };
        }

        // Evaluate the bounding rect untracked, as properties that affect the bounding rect are already tracked
        // at rendering time.
        let bounding_rect = crate::properties::evaluate_no_tracking(|| {
            item_rc.bounding_rect(&geometry, window_adapter)
        });

        if let Some(complex_child_transform) = (T::SUPPORTS_TRANSFORMATIONS
            && window_adapter.renderer().supports_transformations())
        .then(|| item_rc.children_transform())
        .flatten()
        {
            Self::ItemWithTransform {
                bounding_rect,
                transform: complex_child_transform
                    .then_translate(geometry.origin.to_vector().cast())
                    .into(),
                sibling_index,
            }
        } else {
            Self::RegularItem { bounding_rect, offset: geometry.origin.to_vector(), sibling_index }
        }
    }
}

struct PartialRenderingCachedData {
    /// The geometry of the item as it was previously rendered.
    pub data: CachedItemBoundingBoxAndTransform,
    /// The property tracker that should be used to evaluate whether the item needs to be re-rendered
    pub tracker: Option<core::pin::Pin<Box<PropertyTracker>>>,
}
impl PartialRenderingCachedData {
    fn new(data: CachedItemBoundingBoxAndTransform) -> Self {
        Self { data, tracker: None }
    }
}

/// The cache that needs to be held by the Window for the partial rendering
struct PartialRendererCache {
    slab: slab::Slab<PartialRenderingCachedData>,
    generation: usize,
    /// Zenith: ostatnie odwiedziny każdego drzewa
    still: alloc::collections::BTreeMap<usize, Still>,
    /// Zenith: gdzie w ostatniej klatce była treść warstwy przewijania
    view: Option<View>,
}

/// Zenith: Flickable, którego treść jest w warstwie, jej przesunięcie na ekranie i widoczna część.
#[derive(Clone, Copy, PartialEq)]
struct View {
    flickable: (usize, u32),
    shift: LogicalVector,
    clip: LogicalRect,
}

impl View {
    /// `Some(true)`: widać całość, `Some(false)`: nic, `None`: prostokąt treści przecina krawędź.
    fn shows(&self, content: &LogicalRect) -> Option<bool> {
        let rect = content.translate(self.shift);
        match self.clip.contains_rect(&rect) {
            true => Some(true),
            false => (!self.clip.intersects(&rect)).then_some(false),
        }
    }
}

/// Zenith: miejsce drzewa; w warstwie przewijania liczone od jej treści, więc samo przewinięcie go nie zmienia.
#[derive(Clone, Copy)]
struct At {
    transform: ItemTransform,
    /// przycięcie, a w warstwie tylko to, które jedzie razem z treścią
    clip: LogicalRect,
    layer: Option<(usize, u32)>,
    mirrored: bool,
}

impl At {
    fn same(&self, other: &Self) -> bool {
        // przesunięcie dodane i odjęte od ułamka piksela nie zawsze daje tę samą liczbę
        let near = |a: f32, b: f32| a == b || self.layer.is_some() && (a - b).abs() < 0.01;
        let ends = |r: &LogicalRect| [r.min_x(), r.min_y(), r.max_x(), r.max_y()].map(|v| v as f32);
        self.layer == other.layer
            && self.mirrored == other.mirrored
            && self.transform.to_array().iter().zip(other.transform.to_array()).all(|(a, b)| near(*a, b))
            && ends(&self.clip).iter().zip(ends(&other.clip)).all(|(a, b)| near(*a, b))
    }
}

/// Zenith: drzewo, w którym nic się nie zmieniło, klatka omija bez pytania każdego elementu o miejsce.
struct Still {
    at: At,
    /// gdzie była wtedy treść warstwy, w której drzewo leży
    view: Option<View>,
    /// Zasięg elementów drzewa i drzew w nim, we współrzędnych `at`: po usunięciu drzewa do narysowania od nowa.
    extent: LogicalRect,
    rank: u16,
    /// Flickable z tego drzewa, którego treść jest w warstwie przewijania
    layer: Option<(usize, u32)>,
    /// w tamtej klatce nic w drzewie nie było do narysowania
    clean: bool,
    tracker: core::pin::Pin<Box<PropertyTracker>>,
}

impl Default for PartialRendererCache {
    fn default() -> Self {
        Self {
            slab: Default::default(),
            generation: 1,
            still: Default::default(),
            view: None,
        }
    }
}

impl PartialRendererCache {
    /// Returns the generation of the cache. The generation starts at 1 and is increased
    /// whenever the cache is cleared, for example when the GL context is lost.
    pub fn generation(&self) -> usize {
        self.generation
    }

    /// Retrieves a mutable reference to the cached graphics data at index.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut PartialRenderingCachedData> {
        self.slab.get_mut(index)
    }

    /// Inserts data into the cache and returns the index for retrieval later.
    pub fn insert(&mut self, data: PartialRenderingCachedData) -> usize {
        self.slab.insert(data)
    }

    /// Removes the cached graphics data at the given index.
    pub fn remove(&mut self, index: usize) -> PartialRenderingCachedData {
        self.slab.remove(index)
    }

    /// Removes all entries from the cache and increases the cache's generation count, so
    /// that stale index access can be avoided.
    pub fn clear(&mut self) {
        self.slab.clear();
        self.generation += 1;
        self.still.clear();
    }

    /// Zenith: tych drzew następna klatka nie ominie.
    fn stir(&mut self, trees: impl IntoIterator<Item = usize>) {
        for key in trees {
            if let Some(s) = self.still.get_mut(&key) {
                s.clean = false;
            }
        }
    }
}

/// A region composed of a few rectangles that need to be redrawn.
#[derive(Default, Clone)]
pub struct DirtyRegion {
    rectangles: [euclid::Box2D<Coord, LogicalPx>; Self::MAX_COUNT],
    count: usize,
}

impl core::fmt::Debug for DirtyRegion {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?}", &self.rectangles[..self.count])
    }
}

impl DirtyRegion {
    /// The maximum number of rectangles that can be stored in a DirtyRegion
    /// Zenith: przy trzech drobne zmiany w różnych rogach okna zlewały się w prostokąt na pół okna
    pub const MAX_COUNT: usize = 8;

    /// An iterator over the part of the region (they can overlap)
    pub fn iter(&self) -> impl Iterator<Item = euclid::Box2D<Coord, LogicalPx>> + '_ {
        (0..self.count).map(|x| self.rectangles[x])
    }

    /// Add a rectangle to the region.
    ///
    /// Note that if the region becomes too complex, it might be simplified by being bigger than the actual union.
    pub fn add_rect(&mut self, rect: LogicalRect) {
        self.add_box(rect.to_box2d());
    }

    /// Add a box to the region
    ///
    /// Note that if the region becomes too complex, it might be simplified by being bigger than the actual union.
    pub fn add_box(&mut self, mut b: euclid::Box2D<Coord, LogicalPx>) {
        if b.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.count {
            let r = &self.rectangles[i];
            let both = r.union(&b);
            // Zenith: stare i nowe miejsce ruszającego się elementu to jeden prostokąt, a nie dwa z limitu
            if both.area() <= r.area() + b.area() {
                self.rectangles.swap(i, self.count - 1);
                self.count -= 1;
                (b, i) = (both, 0);
                continue;
            }
            i += 1;
        }

        if self.count < Self::MAX_COUNT {
            self.rectangles[self.count] = b;
            self.count += 1;
        } else {
            let best_merge = (0..self.count)
                .map(|i| (i, self.rectangles[i].union(&b).area() - self.rectangles[i].area()))
                .min_by(|a, b| PartialOrd::partial_cmp(&a.1, &b.1).unwrap())
                .expect("There should always be rectangles")
                .0;
            self.rectangles[best_merge] = self.rectangles[best_merge].union(&b);
        }
    }

    /// Make an union of two regions.
    ///
    /// Note that if the region becomes too complex, it might be simplified by being bigger than the actual union
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let mut s = self.clone();
        for o in other.iter() {
            s.add_box(o)
        }
        s
    }

    /// Bounding rectangle of the region.
    #[must_use]
    pub fn bounding_rect(&self) -> LogicalRect {
        self.iter().reduce(|a, b| a.union(&b)).map(|r| r.to_rect()).unwrap_or_default()
    }

    /// Intersection of a region and a rectangle.
    #[must_use]
    pub fn intersection(&self, other: LogicalRect) -> DirtyRegion {
        let mut ret = self.clone();
        let other = other.to_box2d();
        let mut i = 0;
        while i < ret.count {
            if let Some(x) = ret.rectangles[i].intersection(&other) {
                ret.rectangles[i] = x;
            } else {
                ret.count -= 1;
                ret.rectangles.swap(i, ret.count);
                continue;
            }
            i += 1;
        }
        ret
    }

    fn draw_intersects(&self, clipped_geom: LogicalRect) -> bool {
        let b = clipped_geom.to_box2d();
        self.iter().any(|r| r.intersects(&b))
    }
}

impl From<LogicalRect> for DirtyRegion {
    fn from(value: LogicalRect) -> Self {
        let mut s = Self::default();
        s.add_rect(value);
        s
    }
}

/// This enum describes which parts of the buffer passed to the `SoftwareRenderer` may be re-used to speed up painting.
// FIXME: #[non_exhaustive] #3023
#[derive(PartialEq, Eq, Debug, Clone, Default, Copy)]
pub enum RepaintBufferType {
    #[default]
    /// The full window is always redrawn. No attempt at partial rendering will be made.
    NewBuffer,
    /// Only redraw the parts that have changed since the previous call to render().
    ///
    /// This variant assumes that the same buffer is passed on every call to render() and
    /// that it still contains the previously rendered frame.
    ReusedBuffer,

    /// Redraw the part that have changed since the last two frames were drawn.
    ///
    /// This is used when using double buffering and swapping of the buffers.
    SwappedBuffers,
}

/// Map `rect` (relative to its parent) to screen space through `transform` and clip it
/// to `clip_rect`. Returns `None` when nothing of the rectangle is visible.
fn clipped_screen_rect(
    rect: &LogicalRect,
    transform: &ItemTransform,
    clip_rect: &LogicalRect,
) -> Option<LogicalRect> {
    screen_rect(rect, transform)?.intersection(clip_rect)
}

/// Map `rect` (relative to its parent) to screen space through `transform`.
fn screen_rect(rect: &LogicalRect, transform: &ItemTransform) -> Option<LogicalRect> {
    #[cfg(not(slint_int_coord))]
    if !rect.origin.is_finite() {
        // Account for NaN
        return None;
    }

    if rect.is_empty() {
        return None;
    }
    let rect = rect.cast();
    // Fast path for the common case of a pure translation, so that the per-item,
    // per-frame calls of `compute_dirty_regions` skip the four-corner transform.
    let transformed =
        if (transform.m11, transform.m12, transform.m21, transform.m22) == (1., 0., 0., 1.) {
            rect.translate(euclid::vec2(transform.m31, transform.m32))
        } else {
            transform.outer_transformed_rect(&rect)
        };
    Some(transformed.cast())
}

/// Zenith: mniejszy obszar (px) szybciej narysować od nowa, niż składać z dwóch części.
const SCROLL_LAYER_MIN: f32 = 100_000.;

/// Zenith: przewijana treść z pikselami trzymanymi osobno od okna, więc klatka przewijania rysuje tylko odsłonięty pas.
struct ScrollLayer {
    flickable: (usize, u32),
    /// widoczna część treści na ekranie
    clip: LogicalRect,
    /// przesunięcie treści od poprzedniej klatki
    delta: LogicalVector,
    /// co w warstwie jest nieaktualne po przesunięciu, we współrzędnych ekranu
    dirty: DirtyRegion,
    /// element istnieje w tej klatce
    seen: bool,
}

/// Zenith: przycięcie, które niczego nie przycina.
fn endless() -> LogicalRect {
    LogicalRect::new(LogicalPoint::new(-1e9 as Coord, -1e9 as Coord), LogicalSize::new(2e9 as Coord, 2e9 as Coord))
}

/// Put this structure in the renderer to help with partial rendering
///
/// This is constructed from a [`PartialRenderingState`]
pub struct PartialRenderer<'a, T> {
    cache: &'a RefCell<PartialRendererCache>,
    scroll: &'a RefCell<Option<ScrollLayer>>,
    /// The region of the screen which is considered dirty and that should be repainted
    pub dirty_region: DirtyRegion,
    /// Zenith: `dirty_region` bez obszaru, w którym treść warstwy tylko się przesunęła; `None`: nie ma takiego
    pub besides_scroll: Option<DirtyRegion>,
    /// Zenith: okno przewijania, którego treść się przesunęła, a reszta nie musi być rysowana od nowa
    scrolled: Option<LogicalRect>,
    /// The actual renderer which the drawing call will be forwarded to
    pub actual_renderer: T,
    /// The window adapter the renderer is rendering into.
    pub window_adapter: Rc<dyn WindowAdapter>,
    /// What each `BackdropBlur` item reads, including the parts outside of its clip,
    /// see [`Self::expand_to_backdrop_blurs`].
    backdrop_blurs: alloc::vec::Vec<LogicalRect>,
    /// Zenith: ta klatka nie omija żadnego drzewa
    all: bool,
}

impl<'a, T: ItemRenderer + ItemRendererFeatures> PartialRenderer<'a, T> {
    /// Create a new PartialRenderer
    fn new(
        cache: &'a RefCell<PartialRendererCache>,
        scroll: &'a RefCell<Option<ScrollLayer>>,
        initial_dirty_region: DirtyRegion,
        actual_renderer: T,
    ) -> Self {
        let window_adapter = actual_renderer.window().window_adapter();
        Self {
            cache,
            scroll,
            dirty_region: initial_dirty_region,
            besides_scroll: None,
            scrolled: None,
            actual_renderer,
            window_adapter,
            backdrop_blurs: Default::default(),
            all: true,
        }
    }

    /// Zenith: obszar do narysowania w oknie, a przy treści warstwy także w niej.
    fn mark(&mut self, rect: LogicalRect, in_layer: bool) {
        if in_layer && let Some(layer) = self.scroll.borrow_mut().as_mut() {
            layer.dirty.add_rect(rect);
            // przesunięta treść i tak ma całe okno przewijania do sprawdzenia
            if self.scrolled.is_some() {
                return;
            }
        }
        self.dirty_region.add_rect(rect);
    }

    /// Zenith: czy treść `flickable` idzie w tej klatce przez warstwę; `steady`: samo okno przewijania stoi.
    fn scrolls(
        &mut self,
        flickable: (usize, u32),
        delta: LogicalVector,
        clip: &LogicalRect,
        steady: bool,
    ) -> bool {
        let mut scroll = self.scroll.borrow_mut();
        let known = scroll.as_ref().is_some_and(|l| l.flickable == flickable);
        let scale = self.actual_renderer.scale_factor().get();
        // o ułamek piksela nie da się przesunąć gotowych liter
        let whole = |v: Coord| (v as f32 * scale - (v as f32 * scale).round()).abs() < 0.01;
        let large = || clip.area() as f32 * scale * scale >= SCROLL_LAYER_MIN;
        let moved = delta != LogicalVector::default();
        if !steady || !whole(delta.x) || !whole(delta.y) || !(known || moved && large()) {
            if known {
                *scroll = None;
            }
            return false;
        }
        match scroll.as_mut() {
            Some(l) if known && l.clip == *clip => (l.delta, l.seen) = (delta, true),
            _ => {
                let dirty = (*clip).into();
                *scroll = Some(ScrollLayer { flickable, clip: *clip, delta, dirty, seen: true });
                self.dirty_region.add_rect(*clip);
                // tamto okno przewijania oddało warstwę temu, więc narysuje się zwykłą drogą
                if let Some(other) = self.scrolled.take() {
                    self.dirty_region.add_rect(other);
                }
            }
        }
        if moved && let Some(l) = scroll.as_mut() {
            // piksel zapasu, bo krawędź okna przewijania nie musi leżeć na pełnym pikselu
            let (far, edge) = (clip.max(), 1. / scale);
            let mut bare = |x0: Coord, y0: Coord, x1: Coord, y1: Coord| {
                let strip = euclid::Box2D::new(euclid::point2(x0, y0), euclid::point2(x1, y1));
                if let Some(strip) = strip.intersection(&clip.to_box2d()) {
                    l.dirty.add_box(strip);
                }
            };
            let (dx, dy) = (delta.x, delta.y);
            if dy != 0 as Coord {
                let y = if dy < 0 as Coord { far.y + dy - edge as Coord } else { clip.origin.y };
                bare(clip.origin.x, y, far.x, y + dy.abs() + edge as Coord);
            }
            if dx != 0 as Coord {
                let x = if dx < 0 as Coord { far.x + dx - edge as Coord } else { clip.origin.x };
                bare(x, clip.origin.y, x + dx.abs() + edge as Coord, far.y);
            }
            self.scrolled = Some(*clip);
        }
        true
    }

    /// Visit the tree of item and compute what are the dirty regions
    pub fn compute_dirty_regions(
        &mut self,
        component: &ItemTreeRc,
        origin: LogicalPoint,
        size: LogicalSize,
    ) {
        #[derive(Clone, Copy)]
        struct ComputeDirtyRegionState {
            transform_to_screen: ItemTransform,
            old_transform_to_screen: ItemTransform,
            clipped: LogicalRect,
            must_refresh_children: bool,
            /// Depth of the item in the tree, used to index `sibling_counters`.
            depth: usize,
            /// Zenith: element jest treścią tego Flickable
            flickable: Option<(usize, u32)>,
            /// Zenith: element leży w warstwie przewijania tego Flickable
            layer: Option<(usize, u32)>,
            /// Zenith: przesunięcie treści warstwy na ekranie i przycięcie, które jedzie razem z nią
            shift: LogicalVector,
            clip: LogicalRect,
        }

        // Two counters per tree depth to give each item its rank among its z-ordered siblings.
        // `.0` counts every visited item and is what gets stored in the cache entry; `.1`
        // counts only the items that already have a cache entry and is what the stored rank
        // is compared against. New items are skipped in the comparison rank so that an
        // appearing sibling does not shift the ranks of the existing items (their overlap
        // with the new sibling is covered by the new item's own dirty rect), while two
        // existing items can never trade places without at least one comparison rank
        // changing.
        let sibling_counters = RefCell::new(alloc::vec::Vec::<(u16, u16)>::new());

        impl ComputeDirtyRegionState {
            /// Adjust transform_to_screen and old_transform_to_screen to map from item coordinates
            /// to the screen when using it on a child, specified by its children transform.
            fn adjust_transforms_for_child(
                &mut self,
                children_transform: &ItemTransform,
                old_children_transform: &ItemTransform,
            ) {
                self.transform_to_screen = children_transform.then(&self.transform_to_screen);
                self.old_transform_to_screen =
                    old_children_transform.then(&self.old_transform_to_screen);
            }

            /// Zenith: przycina dzieci do prostokąta ekranu.
            fn clip_to(&mut self, rect: LogicalRect) {
                self.clipped = self.clipped.intersection(&rect).unwrap_or_default();
                if self.layer.is_some() {
                    let rect = rect.translate(-self.shift);
                    self.clip = self.clip.intersection(&rect).unwrap_or_default();
                }
            }
        }

        // Zenith: czy odwiedzane drzewo ma coś do narysowania albo zapisania na nowo
        let touched = Cell::new(false);
        // Zenith: zasięg odwiedzanego drzewa i warstwa, w której leży
        let extent = Cell::new(LogicalRect::default());
        let inside = Cell::new(None);
        let (cache, scroll, all) = (self.cache, self.scroll, self.all);
        let around = |tree: &ItemTreeRc,
                      state: &ComputeDirtyRegionState,
                      visit: &mut dyn FnMut()| {
            let key = tree_key(tree);
            let at = At {
                transform: state.transform_to_screen.then_translate((-state.shift).cast()),
                clip: if state.layer.is_some() { state.clip } else { state.clipped },
                layer: state.layer,
                mirrored: crate::mirrored(),
            };
            let view = cache.borrow().view.filter(|v| Some(v.flickable) == state.layer);
            let grown = |by: LogicalRect| {
                if inside.get() == state.layer {
                    extent.set(extent.get().union(&by));
                }
            };
            let ranks = sibling_counters.borrow().get(state.depth).copied().unwrap_or_default();
            let fixed = !state.must_refresh_children
                && state.transform_to_screen == state.old_transform_to_screen;
            if fixed && !all && let Some(s) = cache.borrow().still.get(&key) {
                let mut scroll = scroll.borrow_mut();
                let layer = scroll.as_mut().filter(|l| Some(l.flickable) == s.layer);
                let shown = |v: Option<View>| v.and_then(|v| v.shows(&s.extent));
                if s.clean
                    && s.at.same(&at)
                    && (s.view == view || shown(view).is_some() && shown(view) == shown(s.view))
                    && ranks == (s.rank, s.rank)
                    && s.layer.is_some() == layer.is_some()
                    && !s.tracker.is_dirty()
                {
                    if let Some(l) = layer {
                        (l.delta, l.seen) = (Default::default(), true);
                    }
                    if let Some(c) = sibling_counters.borrow_mut().get_mut(state.depth) {
                        *c = (c.0.saturating_add(1), c.1.saturating_add(1));
                    }
                    s.tracker.as_ref().register_as_dependency_to_current_binding();
                    grown(s.extent);
                    return;
                }
            }
            let old = cache.borrow_mut().still.remove(&key);
            let tracker = old.map_or_else(Default::default, |s| s.tracker);
            let seen = || scroll.borrow().as_ref().filter(|l| l.seen).map(|l| l.flickable);
            let (seen_before, outer) = (seen(), touched.replace(false));
            let outer_tree = (extent.take(), inside.replace(state.layer));
            let steady = tracker.as_ref().evaluate_steady(visit);
            let own = extent.replace(outer_tree.0);
            inside.set(outer_tree.1);
            grown(own);
            let clean = steady && !touched.get();
            touched.set(outer || !clean);
            let layer = seen().filter(|_| seen_before.is_none());
            let still = Still { at, view, extent: own, rank: ranks.0, layer, clean, tracker };
            cache.borrow_mut().still.insert(key, still);
        };

        crate::item_tree::visit_trees(
            component,
            crate::item_tree::TraversalOrder::BackToFront,
            &mut |component, item, index, state: &ComputeDirtyRegionState| {
                let mut new_state = *state;
                let item_rc = ItemRc::new(component.clone(), index);

                let my_sibling_index = {
                    let depth = state.depth;
                    let mut counters = sibling_counters.borrow_mut();
                    if counters.len() <= depth + 1 {
                        counters.resize(depth + 2, (0, 0));
                    }
                    counters[depth + 1] = (0, 0); // this item's children restart at zero
                    let idx = counters[depth].0;
                    counters[depth].0 = idx.saturating_add(1);
                    idx
                };
                new_state.depth = state.depth + 1;
                new_state.flickable = (T::SUPPORTS_SCROLL_LAYER
                    && ItemRef::downcast_pin::<Flickable>(item).is_some())
                .then(|| (tree_key(component), index));

                let new_geom = CachedItemBoundingBoxAndTransform::new::<T>(
                    &item_rc,
                    &self.window_adapter,
                    my_sibling_index,
                );

                // The region the item covers on screen. It is merged into the extent of the
                // owning tree so that destroying the tree can repaint that region
                // (see `PartialRenderingState::free_graphics_resources`), and it doubles as
                // the item's current-position dirty rect in the branches below.
                let whole = screen_rect(new_geom.bounding_rect(), &state.transform_to_screen);
                let new_screen_rect =
                    whole.and_then(|r| r.intersection(&state.clipped)).unwrap_or_default();
                if inside.get() == state.layer {
                    let part = match state.layer {
                        Some(_) => whole.and_then(|r| r.translate(-state.shift).intersection(&state.clip)),
                        None => Some(new_screen_rect),
                    };
                    if let Some(part) = part.filter(|r| !r.is_empty()) {
                        extent.set(extent.get().union(&part));
                    }
                }

                let rendering_data = item.cached_rendering_data_offset();
                let mut cache = self.cache.borrow_mut();

                if T::SUPPORTS_BACKDROP_BLUR
                    && !new_screen_rect.is_empty()
                    && ItemRef::downcast_pin::<BackdropBlur>(item).is_some()
                    && let Some(sampled) =
                        screen_rect(new_geom.bounding_rect(), &state.transform_to_screen)
                {
                    self.backdrop_blurs.push(sampled);
                    touched.set(true);
                }

                match rendering_data.get_entry(&mut cache) {
                    Some(PartialRenderingCachedData { data: cached_geom, tracker }) => {
                        let rendering_dirty = tracker.as_ref().is_some_and(|tr| tr.is_dirty());

                        // Repaint when the rank among the previously known siblings changed,
                        // in either direction: two items cannot trade places in the stacking
                        // order with both comparison ranks unchanged, and since an overlap is
                        // within both items' rects, repainting the changed one(s) covers it.
                        // Only a decrease is not enough: in a permutation of three or more
                        // items a pair can flip while one member keeps its rank and the other
                        // only rises. A saturated rank (>65535 siblings) always repaints.
                        let comparison_sibling_index = {
                            let mut counters = sibling_counters.borrow_mut();
                            let idx = counters[state.depth].1;
                            counters[state.depth].1 = idx.saturating_add(1);
                            idx
                        };
                        let old_sibling_index =
                            core::mem::replace(cached_geom.sibling_index(), my_sibling_index);
                        let sibling_index_changed = my_sibling_index == u16::MAX
                            || comparison_sibling_index != old_sibling_index;
                        new_state.must_refresh_children |= sibling_index_changed;

                        let geometry_changed = !cached_geom.same_geometry(&new_geom);
                        if let Some(flickable) = state.flickable
                            && state.layer.is_none()
                        {
                            let at = new_geom.transform();
                            let was = cached_geom.transform();
                            let delta = euclid::vec2(at.m31 - was.m31, at.m32 - was.m32).cast();
                            let steady = !new_state.must_refresh_children
                                && state.transform_to_screen == state.old_transform_to_screen;
                            if self.scrolls(flickable, delta, &state.clipped, steady) {
                                touched.set(touched.get() || delta != LogicalVector::default());
                                // stare piksele jadą razem z treścią, więc dla jej elementów nic się nie przesunęło
                                new_state.adjust_transforms_for_child(&at, &at);
                                let to = new_state.transform_to_screen;
                                new_state.layer = Some(flickable);
                                new_state.shift = euclid::vec2(to.m31, to.m32).cast();
                                new_state.clip = endless();
                                *cached_geom = new_geom;
                                let (shift, clip) = (new_state.shift, state.clipped);
                                cache.view = Some(View { flickable, shift, clip });
                                return ItemVisitorResult::Continue(new_state);
                            }
                        }
                        if ItemRef::downcast_pin::<Clip>(item).is_some()
                            || ItemRef::downcast_pin::<Opacity>(item).is_some()
                        {
                            // When the opacity or the clip change, this will impact all the children, including
                            // the ones outside the element, regardless if they are themselves dirty or not.
                            new_state.must_refresh_children |= rendering_dirty || geometry_changed;

                            if rendering_dirty {
                                // Destroy the tracker as we we might not re-render this clipped item but it would stay dirty
                                *tracker = None;
                            }
                        }

                        if geometry_changed
                            || rendering_dirty
                            || new_state.must_refresh_children
                            || state.transform_to_screen != state.old_transform_to_screen
                        {
                            touched.set(true);
                        }

                        if geometry_changed {
                            let old_transform = cached_geom.transform();
                            self.mark_dirty_rect(
                                cached_geom.bounding_rect(),
                                state.old_transform_to_screen,
                                &state.clipped,
                                state.layer.is_some(),
                            );
                            self.mark(new_screen_rect, state.layer.is_some());

                            new_state
                                .adjust_transforms_for_child(&new_geom.transform(), &old_transform);

                            *cached_geom = new_geom;
                            // Zenith: bez przycięcia do listy warstwa odsłoniłaby pas od krawędzi okna
                            new_state.flickable = None;

                            return ItemVisitorResult::Continue(new_state);
                        }

                        new_state.adjust_transforms_for_child(
                            &cached_geom.transform(),
                            &cached_geom.transform(),
                        );

                        let moved = state.must_refresh_children
                            || sibling_index_changed
                            || new_state.transform_to_screen != new_state.old_transform_to_screen;

                        if rendering_dirty {
                            self.mark(new_screen_rect, state.layer.is_some());
                            if moved {
                                self.mark_dirty_rect(
                                    cached_geom.bounding_rect(),
                                    state.old_transform_to_screen,
                                    &state.clipped,
                                    state.layer.is_some(),
                                );
                            }

                            ItemVisitorResult::Continue(new_state)
                        } else {
                            if moved {
                                self.mark_dirty_rect(
                                    cached_geom.bounding_rect(),
                                    state.old_transform_to_screen,
                                    &state.clipped,
                                    state.layer.is_some(),
                                );
                                self.mark(new_screen_rect, state.layer.is_some());
                            } else if let Some(tr) = &tracker {
                                tr.as_ref().register_as_dependency_to_current_binding();
                            }

                            if let CachedItemBoundingBoxAndTransform::ClipItem {
                                geometry, ..
                            } = &cached_geom
                            {
                                let clip = state
                                    .transform_to_screen
                                    .outer_transformed_rect(&geometry.cast())
                                    .cast()
                                    .union(
                                        &state
                                            .old_transform_to_screen
                                            .outer_transformed_rect(&geometry.cast())
                                            .cast(),
                                    );
                                new_state.clip_to(clip);
                                if new_state.clipped.is_empty() {
                                    return ItemVisitorResult::SkipChildren;
                                }
                            }
                            ItemVisitorResult::Continue(new_state)
                        }
                    }
                    None => {
                        touched.set(true);
                        let cache_entry = PartialRenderingCachedData::new(new_geom.clone());
                        rendering_data.cache_index.set(cache.insert(cache_entry));
                        rendering_data.cache_generation.set(cache.generation());

                        new_state.adjust_transforms_for_child(
                            &new_geom.transform(),
                            &new_geom.transform(),
                        );

                        if let CachedItemBoundingBoxAndTransform::ClipItem { geometry, .. } =
                            new_geom
                        {
                            new_state.clip_to(
                                state
                                    .transform_to_screen
                                    .outer_transformed_rect(&geometry.cast())
                                    .cast(),
                            );
                        }

                        self.mark(new_screen_rect, state.layer.is_some());
                        if new_state.clipped.is_empty() {
                            ItemVisitorResult::SkipChildren
                        } else {
                            ItemVisitorResult::Continue(new_state)
                        }
                    }
                }
            },
            &around,
            -1,
            &{
                let initial_transform =
                    euclid::Transform2D::translation(origin.x as f32, origin.y as f32);
                ComputeDirtyRegionState {
                    transform_to_screen: initial_transform,
                    old_transform_to_screen: initial_transform,
                    clipped: LogicalRect::from_size(size),
                    must_refresh_children: false,
                    depth: 0,
                    flickable: None,
                    layer: None,
                    shift: Default::default(),
                    clip: endless(),
                }
            },
        );
    }

    /// Adds everything that each backdrop blur reading from `region` reads,
    /// because a blur changes as a whole when anything beneath it changes,
    /// and it must read the same freshly drawn pixels as in a full redraw.
    fn expand_to_backdrop_blurs(&self, mut region: DirtyRegion) -> DirtyRegion {
        let mut blurs = self.backdrop_blurs.clone();
        while let Some(index) = blurs.iter().position(|sampled| region.draw_intersects(*sampled)) {
            region.add_rect(blurs.swap_remove(index));
        }
        region
    }

    fn mark_dirty_rect(
        &mut self,
        rect: &LogicalRect,
        transform: ItemTransform,
        clip_rect: &LogicalRect,
        in_layer: bool,
    ) {
        if let Some(rect) = clipped_screen_rect(rect, &transform, clip_rect) {
            self.mark(rect, in_layer);
        }
    }

    fn do_rendering(
        cache: &RefCell<PartialRendererCache>,
        rendering_data: &CachedRenderingData,
        item_rc: &ItemRc,
        render_fn: impl FnOnce(),
    ) {
        let mut cache = cache.borrow_mut();
        // Zenith: zapis o spokojnym drzewie nie zna śledzenia, które powstaje dopiero tutaj
        let tree = item_rc.item_tree();
        if rendering_data.get_entry(&mut cache).is_some_and(|e| e.tracker.is_none())
            && cache.still.get(&tree_key(tree)).is_some_and(|s| s.clean)
        {
            cache.stir(core::iter::once(tree_key(tree)).chain(trees_above(tree)));
        }
        if let Some(entry) = rendering_data.get_entry(&mut cache) {
            entry
                .tracker
                .get_or_insert_with(|| Box::pin(PropertyTracker::default()))
                .as_ref()
                .evaluate(render_fn);
        } else {
            // This item was created between the computation of the dirty region and the actual rendering.
            // Register a dependency to the geometry since this wasn't done before
            item_rc.geometry();
            render_fn();
        }
    }

    /// Move the actual renderer
    pub fn into_inner(self) -> T {
        self.actual_renderer
    }

    /// Whether an item with this bounding rect is visible in the clip and dirty region.
    fn item_is_drawn(&self, item_bounding_rect: &LogicalRect) -> bool {
        self.get_current_clip().intersection(item_bounding_rect).is_some_and(|clipped_geom| {
            let screen_geom =
                self.current_transform().outer_transformed_rect(&clipped_geom.cast()).cast();
            self.dirty_region.draw_intersects(screen_geom)
        })
    }
}

/// Zenith: rysuje element w odbitym miejscu okna; jego wnętrze zostaje nieodbite.
fn mirrored<T: ItemRenderer, R>(
    renderer: &mut T,
    size: LogicalSize,
    draw: impl FnOnce(&mut T) -> R,
) -> R {
    if !crate::mirrored() {
        return draw(renderer);
    }
    renderer.save_state();
    renderer.mirror(size);
    let ret = draw(renderer);
    renderer.restore_state();
    ret
}

macro_rules! forward_rendering_call {
    (draw $fn:ident($Ty:ty)) => {
        fn $fn(&mut self, obj: Pin<&$Ty>, item_rc: &ItemRc, size: LogicalSize) {
            Self::do_rendering(&self.cache, &obj.cached_rendering_data, item_rc, || {
                mirrored(&mut self.actual_renderer, size, |r| r.$fn(obj, item_rc, size));
            });
        }
    };
    (fn $fn:ident($Ty:ty) $(-> $Ret:ty)?) => {
        fn $fn(&mut self, obj: Pin<&$Ty>, item_rc: &ItemRc, size: LogicalSize) $(-> $Ret)? {
            let mut ret = None;
            Self::do_rendering(&self.cache, &obj.cached_rendering_data, item_rc, || {
                ret = Some(self.actual_renderer.$fn(obj, item_rc, size));
            });
            ret.unwrap_or_default()
        }
    };
}

macro_rules! forward_rendering_call2 {
    (fn $fn:ident($Ty:ty) $(-> $Ret:ty)?) => {
        fn $fn(&mut self, obj: Pin<&$Ty>, item_rc: &ItemRc, size: LogicalSize, cache: &CachedRenderingData) $(-> $Ret)? {
            let mut ret = None;
            Self::do_rendering(&self.cache, &cache, item_rc, || {
                ret = Some(mirrored(&mut self.actual_renderer, size, |r| r.$fn(obj, item_rc, size, &cache)));
            });
            ret.unwrap_or_default()
        }
    };
}

impl<T: ItemRenderer + ItemRendererFeatures> ItemRenderer for PartialRenderer<'_, T> {
    fn skips_tree(&self, tree: &ItemTreeRc) -> bool {
        let cache = self.cache.borrow();
        // drzewo z warstwą przewijania musi oddać jej przesunięcie, nawet gdy samo nic nie rysuje
        cache.still.get(&tree_key(tree)).filter(|s| s.layer.is_none()).is_some_and(|s| {
            let shift = match s.at.layer {
                None => LogicalVector::default(),
                layer => match cache.view.filter(|v| Some(v.flickable) == layer) {
                    Some(view) => view.shift,
                    None => return false,
                },
            };
            !self.dirty_region.draw_intersects(s.extent.translate(shift))
        })
    }

    fn filter_item(
        &mut self,
        item_rc: &ItemRc,
        window_adapter: &Rc<dyn WindowAdapter>,
    ) -> (bool, LogicalPoint, Option<LogicalSize>) {
        let item = item_rc.borrow();
        let rendering_data = item.cached_rendering_data_offset();

        // The entry is fresh: compute_dirty_regions() refreshes it every frame.
        let cached = {
            let mut cache = self.cache.borrow_mut();
            rendering_data.get_entry(&mut cache).map(|e| {
                let draw = self.item_is_drawn(e.data.bounding_rect());
                let offset = match &e.data {
                    CachedItemBoundingBoxAndTransform::RegularItem { offset, .. } => Some(*offset),
                    _ => None,
                };
                (draw, offset)
            })
        };

        // Items that are not drawn only need their origin; this skips e.g. shaping off-screen text.
        if let Some((false, Some(offset))) = cached {
            return (false, offset.to_point(), None);
        }

        // Query untracked, as the bounding rect calculation already registers a dependency on the geometry.
        let item_geometry = crate::properties::evaluate_no_tracking(|| item_rc.geometry());
        let draw = cached.map(|(draw, _)| draw).unwrap_or_else(|| {
            // The item was created between the computation of the dirty region and the
            // actual rendering.
            self.item_is_drawn(&item_rc.bounding_rect(&item_geometry, window_adapter))
        });

        (draw, item_geometry.origin, Some(item_geometry.size))
    }

    forward_rendering_call2!(fn draw_rectangle(dyn RenderRectangle));
    forward_rendering_call2!(fn draw_border_rectangle(dyn RenderBorderRectangle));
    forward_rendering_call2!(fn draw_window_background(dyn RenderRectangle));
    forward_rendering_call2!(fn draw_image(dyn RenderImage));
    forward_rendering_call2!(fn draw_text(dyn RenderText));
    forward_rendering_call!(draw draw_text_input(TextInput));
    #[cfg(feature = "path")]
    forward_rendering_call!(draw draw_path(Path));
    forward_rendering_call!(draw draw_box_shadow(BoxShadow));
    forward_rendering_call!(draw draw_backdrop_blur(BackdropBlur));

    forward_rendering_call!(fn visit_clip(Clip) -> RenderingResult);
    forward_rendering_call!(fn visit_opacity(Opacity) -> RenderingResult);
    forward_rendering_call!(fn visit_layer(Layer) -> RenderingResult);

    fn visit_flickable(&mut self, item_rc: &ItemRc, size: LogicalSize) -> RenderingResult {
        let scroll = self.scroll;
        let key = (tree_key(item_rc.item_tree()), item_rc.index());
        let ret = self.actual_renderer.visit_flickable(item_rc, size);
        let own = |l: &mut ScrollLayer| {
            (l.flickable == key).then(|| (l.delta, l.clip, core::mem::take(&mut l.dirty)))
        };
        let Some((delta, clip, dirty)) = scroll.borrow_mut().as_mut().and_then(own) else {
            return ret;
        };
        let Some(fresh) = self.actual_renderer.begin_scroll_layer(delta, size) else {
            // cały obszar i tak jest do narysowania w oknie, więc treść idzie zwykłą drogą
            *scroll.borrow_mut() = None;
            return ret;
        };
        let dirty = if fresh { clip.into() } else { dirty };
        let window = core::mem::replace(&mut self.dirty_region, dirty);
        let adapter = self.window_adapter.clone();
        let index = item_rc.index() as isize;
        crate::item_rendering::render_item_children(self, item_rc.item_tree(), index, &adapter);
        let dirty = core::mem::replace(&mut self.dirty_region, window);
        self.actual_renderer.end_scroll_layer(&dirty);
        RenderingResult::ContinueRenderingWithoutChildren
    }

    fn combine_clip(&mut self, rect: LogicalRect, radius: LogicalBorderRadius) -> bool {
        self.actual_renderer.combine_clip(rect, radius)
    }

    fn get_current_clip(&self) -> LogicalRect {
        self.actual_renderer.get_current_clip()
    }

    fn translate(&mut self, distance: LogicalVector) {
        self.actual_renderer.translate(distance)
    }
    fn current_transform(&self) -> ItemTransform {
        self.actual_renderer.current_transform()
    }

    fn rotate(&mut self, angle_in_degrees: f32) {
        self.actual_renderer.rotate(angle_in_degrees)
    }

    fn scale(&mut self, x_factor: f32, y_factor: f32) {
        self.actual_renderer.scale(x_factor, y_factor)
    }

    fn apply_opacity(&mut self, opacity: f32) {
        self.actual_renderer.apply_opacity(opacity)
    }

    fn global_alpha_transparent(&self) -> bool {
        self.actual_renderer.global_alpha_transparent()
    }

    fn save_state(&mut self) {
        self.actual_renderer.save_state()
    }

    fn restore_state(&mut self) {
        self.actual_renderer.restore_state()
    }

    fn scale_factor(&self) -> ScaleFactor {
        self.actual_renderer.scale_factor()
    }

    fn draw_cached_pixmap(
        &mut self,
        item_rc: &ItemRc,
        update_fn: &dyn Fn(&mut dyn FnMut(u32, u32, &[u8])),
    ) {
        self.actual_renderer.draw_cached_pixmap(item_rc, update_fn)
    }

    fn draw_string(&mut self, string: &str, color: crate::Color) {
        self.actual_renderer.draw_string(string, color)
    }

    fn draw_image_direct(&mut self, image: crate::graphics::image::Image) {
        self.actual_renderer.draw_image_direct(image)
    }

    fn window(&self) -> &crate::window::WindowInner {
        self.actual_renderer.window()
    }

    fn as_any(&mut self) -> Option<&mut dyn core::any::Any> {
        self.actual_renderer.as_any()
    }
}

/// This struct holds the state of the partial renderer between different frames, in particular the cache of the bounding rect
/// of each item. This permits a more fine-grained computation of the region that needs to be repainted.
#[derive(Default)]
pub struct PartialRenderingState {
    partial_cache: RefCell<PartialRendererCache>,
    scroll: RefCell<Option<ScrollLayer>>,
    /// Zenith: jak `force_dirty`, ale po usuniętych elementach treści, więc jedzie razem z nią
    force_dirty_scroll: RefCell<DirtyRegion>,
    /// This is the area which we are going to redraw in the next frame, no matter if the items are dirty or not
    force_dirty: RefCell<DirtyRegion>,
    /// Force a redraw in the next frame, no matter what's dirty. Use only as a last resort.
    force_screen_refresh: Cell<bool>,
    /// Zenith: numer następnego drzewa z `NEW_TREES`
    new_tree: Cell<usize>,
}

impl PartialRenderingState {
    /// Creates a partial renderer that's initialized with the partial rendering caches maintained in this state structure.
    /// Call [`Self::apply_dirty_region`] after this function to compute the correct partial rendering region.
    pub fn create_partial_renderer<T: ItemRenderer + ItemRendererFeatures>(
        &self,
        renderer: T,
    ) -> PartialRenderer<'_, T> {
        PartialRenderer::new(&self.partial_cache, &self.scroll, DirtyRegion::default(), renderer)
    }

    /// Compute the correct partial rendering region based on the components to be drawn, the bounding rectangles of
    /// changes items within, and the current repaint buffer type. Returns the computed dirty region just for this frame.
    /// The provided buffer_dirty_region specifies which area of the buffer is known to *additionally* require repainting,
    /// where `None` means that buffer is not known to be dirty beyond what applies to this frame (reused buffer).
    pub fn apply_dirty_region<T: ItemRenderer + ItemRendererFeatures>(
        &self,
        partial_renderer: &mut PartialRenderer<'_, T>,
        components: &[(ItemTreeWeak, LogicalPoint)],
        logical_window_size: LogicalSize,
        dirty_region_of_existing_buffer: Option<DirtyRegion>,
    ) -> DirtyRegion {
        if !partial_renderer.actual_renderer.has_scroll_layer() {
            *self.scroll.borrow_mut() = None;
        }
        if let Some(layer) = self.scroll.borrow_mut().as_mut() {
            layer.seen = false;
        }
        partial_renderer.all = crate::item_tree::NEW_TREES.with(|n| {
            let n = n.borrow();
            let from = self.new_tree.replace(n.first + n.above.len());
            let known = from.checked_sub(n.first);
            let above = n.above.iter().skip(known.unwrap_or(n.above.len()));
            self.partial_cache.borrow_mut().stir(above.flatten().copied());
            known.is_none()
        });
        for (component, origin) in components {
            if let Some(component) = crate::item_tree::ItemTreeWeak::upgrade(component) {
                partial_renderer.compute_dirty_regions(&component, *origin, logical_window_size);
            }
        }

        let screen_region = LogicalRect::from_size(logical_window_size);

        let gone = self.force_dirty_scroll.take();
        let mut scroll = self.scroll.borrow_mut();
        if self.force_screen_refresh.get() || scroll.as_ref().is_some_and(|l| !l.seen) {
            *scroll = None;
        }
        if let Some(layer) = scroll.as_mut() {
            for b in gone.iter() {
                if let Some(b) = b.translate(layer.delta).intersection(&layer.clip.to_box2d()) {
                    layer.dirty.add_box(b);
                    if partial_renderer.scrolled.is_none() {
                        partial_renderer.dirty_region.add_box(b);
                    }
                }
            }
        }
        drop(scroll);

        // Collect the regions accumulated in `force_dirty` (destroyed item trees,
        // `mark_dirty_region` calls) only now: repeater instances are dropped by
        // `ensure_tree_instantiated` inside `draw_contents`, after the partial renderer
        // for the frame was already created.
        partial_renderer.dirty_region =
            partial_renderer.dirty_region.union(&self.force_dirty.take());

        if self.force_screen_refresh.take() {
            partial_renderer.dirty_region = screen_region.into();
        }
        if let Some(clip) = partial_renderer.scrolled {
            // inny bufor niż ostatnio albo rozmycie tła czyta też piksele, których przewinięcie nie zmieniło
            if dirty_region_of_existing_buffer.is_none() && partial_renderer.backdrop_blurs.is_empty() {
                let rest = partial_renderer.dirty_region.intersection(screen_region);
                partial_renderer.besides_scroll = Some(rest);
            }
            partial_renderer.dirty_region.add_rect(clip);
        }

        let region_to_repaint =
            partial_renderer.expand_to_backdrop_blurs(partial_renderer.dirty_region.clone());

        partial_renderer.dirty_region = match dirty_region_of_existing_buffer {
            Some(dirty_region) => {
                partial_renderer.expand_to_backdrop_blurs(region_to_repaint.union(&dirty_region))
            }
            None => region_to_repaint.clone(),
        }
        .intersection(screen_region);

        region_to_repaint
    }

    /// Add the specified region to the list of regions to include in the next rendering.
    pub fn mark_dirty_region(&self, region: DirtyRegion) {
        self.force_dirty.replace_with(|r| r.union(&region));
    }

    /// Call this from your renderer's `free_graphics_resources` function to ensure that the cached item geometries
    /// are cleared for the destroyed items in the item tree, and that the screen region the tree
    /// covered is repainted in the next frame.
    pub fn free_graphics_resources(
        &self,
        component: crate::item_tree::ItemTreeRef,
        items: &mut dyn Iterator<Item = Pin<ItemRef<'_>>>,
    ) {
        let mut cache = self.partial_cache.borrow_mut();

        let tree_key = vtable::VRef::as_ptr(component).as_ptr() as usize;
        if let Some(gone) = cache.still.remove(&tree_key) {
            match cache.view.filter(|v| Some(v.flickable) == gone.at.layer) {
                _ if gone.at.layer.is_none() => self.force_dirty.borrow_mut().add_rect(gone.extent),
                Some(view) => {
                    let rect = gone.extent.translate(view.shift).intersection(&view.clip);
                    let rect = rect.unwrap_or_default();
                    self.force_dirty.borrow_mut().add_rect(rect);
                    self.force_dirty_scroll.borrow_mut().add_rect(rect);
                }
                None => self.force_screen_refresh.set(true),
            }
        }

        for item in items {
            item.cached_rendering_data_offset().release(&mut cache);
        }
    }

    /// Zenith: koniec klatki. Drzewo zabrudzone w jej trakcie trzymałoby następne zmiany u siebie i nie obudziło okna.
    pub fn settle(&self) {
        for s in self.partial_cache.borrow_mut().still.values_mut() {
            s.clean &= !s.tracker.take_dirty();
        }
    }

    /// Clears the partial rendering cache. Use this for example when the entire underlying window surface changes.
    pub fn clear_cache(&self) {
        self.partial_cache.borrow_mut().clear();
        *self.scroll.borrow_mut() = None;
    }

    /// Force re-rendering of the entire window region the next time a partial renderer is created.
    pub fn force_screen_refresh(&self) {
        self.force_screen_refresh.set(true);
    }
}

#[test]
fn dirty_region_ignores_empty_rects() {
    // `compute_dirty_regions` feeds the empty rect of an invisible item into
    // `add_rect`; it must not drag the region towards the empty rect's origin.
    let mut region = DirtyRegion::default();
    region.add_rect(LogicalRect::default());
    assert_eq!(region.iter().count(), 0);
    let real = LogicalRect::new(LogicalPoint::new(10., 10.), LogicalSize::new(16., 16.));
    region.add_rect(real);
    region.add_rect(LogicalRect::default());
    assert_eq!(region.bounding_rect(), real);
}

#[test]
fn dirty_region_no_intersection() {
    let mut region = DirtyRegion::default();
    region.add_rect(LogicalRect::new(LogicalPoint::new(10., 10.), LogicalSize::new(16., 16.)));
    region.add_rect(LogicalRect::new(LogicalPoint::new(100., 100.), LogicalSize::new(16., 16.)));
    region.add_rect(LogicalRect::new(LogicalPoint::new(200., 100.), LogicalSize::new(16., 16.)));
    let i = region
        .intersection(LogicalRect::new(LogicalPoint::new(50., 50.), LogicalSize::new(10., 10.)));
    assert_eq!(i.iter().count(), 0);
}
