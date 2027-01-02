//! Managed UI (declarative) front end + CanopusConnect sync skeleton.
//!
//! Performance contract (the Aeris renderer this replaces redrew at 250 ms
//! and felt laggy on device):
//! - The 1 s timer only runs while the page is visible.
//! - A tick rebuilds the declarative tree only when the displayed content
//!   actually changed (see `signature`): on the home/detail pages that is
//!   once per second for the countdown text/bar (list rows themselves
//!   show no code), on static pages (about/delete) never. Sync arrivals
//!   redraw immediately when visible. While visible, crossing a 30 s
//!   period boundary also pops the o65m_core super-island toast
//!   (see `pill`) when the settings switch enables it (default off).

use bandtotp_core::{
    sync::{SyncReceiver, TRANSACTION_TIMEOUT_MS},
    Algorithm, Entry, MAX_ENTRIES, MAX_UNIX_MS, MIN_UNIX_MS,
};
use canopus_abi::{
    AppEntryV1, CanopusContext, CanopusTimeObj, ContextV1, ModuleDescriptorV1, StatusWriterV1,
    UiActionRowPropsV1, UiEntryV1, UiEventV1, UiNavigationPagePropsV1, UiSectionPropsV1,
    UiStatusRowPropsV1, UiSwitchRowPropsV1, UiVisualV1, ABI_MAJOR, ABI_MINOR, CONNECT_BINARY,
    CONNECT_DATA_MAX, SVC_CONNECT, SVC_FS, SVC_LAUNCHER, SVC_TIME, UI_EVENT_ACTIVATE,
    UI_EVENT_VALUE_CHANGED, UI_OK,
};
use canopus_runtime::connect;
use core::{
    cell::RefCell,
    ffi::{c_char, c_void},
    fmt::Write as _,
    mem::size_of,
    ptr::{null, null_mut},
};

use crate::{
    icons::{self, Upload},
    pill,
    services::services_has,
    storage,
};

const TICK_MS: u32 = 1_000;
const CLOCK_REALTIME: u32 = 0;
const APP_NAME: &core::ffi::CStr = c"BandAuth";
/// Launcher icon bundled via `[resources].files` in Canopus.toml; the
/// Supervisor unpacks it to this path (128x128 LVGL I8 `.bin`, same
/// format as sleep-h4-o65m's launcher icon).
const LAUNCHER_ICON: &core::ffi::CStr = c"/data/canopus/m.bandauth/bandauth_launcher.bin";
/// Declarative trees are capped at 32 nodes / 1536 string bytes
/// (`CANOPUS_UI_MAX_NODES` / `CANOPUS_UI_STRING_CAPACITY`), so the entry
/// list is paged instead of rendering all 32 entries at once. Each home
/// entry is a horizontal section (52x52 provider icon or spacer + an
/// action row with issuer/account, no code — codes live on the detail
/// page), 3 nodes per entry. Worst-case home tree: page + section +
/// status + countdown bar (track+fill) + notice + 6 entries x 3 +
/// section + prev/next + settings + about = 29 nodes. String bytes stay well
/// under the cap with title/account truncation below.
const PAGE_SIZE: usize = 6;
/// Home list row geometry: one rounded card (416 wide inside the 432
/// content width) holding the 52x52 icon and the issuer/account action
/// row, so the icon sits inside the same box as the text (v1.3.0 had
/// it outside the row card). The card is the outer section painted
/// with a background + corner radius; the action row inside is made
/// transparent so only one box shows, keeping its tap target and
/// chevron. 16 px card padding + 52 icon + 12 gap + 320 row = 416.
const LIST_ICON_SIZE: i16 = 52;
const LIST_CARD_WIDTH: i16 = 416;
const LIST_CARD_PADDING: i16 = 16;
const LIST_ROW_WIDTH: i16 = 320;
const LIST_ROW_GAP: i16 = 12;
const LIST_CARD_RADIUS: i16 = 28;
const LIST_CARD_RGB: u32 = 0x0023_232B;
/// `CANOPUS_UI_COLOR_TRANSPARENT`: host sets background opacity 0.
const UI_COLOR_TRANSPARENT: u16 = 10;
/// Home countdown bar period: the common TOTP period. Entries with a
/// custom period still show their own remaining time on the detail
/// page; the home bar/status track the soonest refresh over 30 s.
const HOME_PERIOD_SECS: u32 = 30;

const EV_ABOUT: u32 = 2;
const EV_DELETE: u32 = 3;
const EV_CONFIRM_DELETE: u32 = 4;
const EV_CANCEL_DELETE: u32 = 5;
const EV_PREV_PAGE: u32 = 6;
const EV_NEXT_PAGE: u32 = 7;
const EV_SETTINGS: u32 = 8;
const EV_PILL_TOGGLE: u32 = 9;
const EV_ENTRY_BASE: u32 = 100;

// `struct canopus_ui_component_props_v1` / `struct canopus_ui_layout_v1` /
// `struct canopus_ui_style_v1` from sdk/c/canopus_ui.h; the Rust ABI crate
// does not bind them yet.
const UI_NODE_IMAGE: u16 = 12;
const UI_NODE_FLAG_VISIBLE: u32 = 1 << 4;
const UI_ALIGN_START: u8 = 1;
const UI_AXIS_HORIZONTAL: u8 = 1;
const UI_ALIGN_CENTER: u8 = 2;
/// `enum canopus_ui_text_style`: BODY is MiSans Medium 24, TITLE is 28
/// (host_label_style in canopus_ui_host.c).
const UI_TEXT_BODY: u32 = 0;
const UI_TEXT_TITLE: u32 = 1;
const UI_FONT_BODY_PX: u32 = 24;
const UI_FONT_TITLE_PX: u32 = 28;
/// `CANOPUS_UI_CAP_FONT`: arbitrary `visual.font_px` on label nodes. The
/// o65m target pack binds the native font factory/lifecycle symbols
/// (EVID-UI-O65M-FONT-LIFECYCLE-001) and the host advertises the bit, but
/// an older Supervisor on the watch may not, so the big code size is only
/// used when the running host declares it; otherwise the code falls back
/// to the TITLE style. Submitting an unsupported font_px would fail the
/// whole tree commit.
const UI_CAP_FONT: u32 = 1 << 17;
/// Detail-page code size when CAP_FONT is available: clearly larger than
/// the 28 px TITLE style, still narrow enough that an 8-digit grouped
/// code fits the 432-wide content area on one line.
const CODE_FONT_PX: u16 = 44;
/// `CANOPUS_UI_VISUAL_FLAG_BACKGROUND_RGB`.
const UI_VISUAL_FLAG_BACKGROUND_RGB: u32 = 1 << 1;
/// Remaining-time bar, self-drawn from two nested sections (track +
/// fill) instead of the PROGRESS component: the host writes
/// `foreground_rgb` as style property 88 with selector 0 (main part
/// only), while an LVGL bar's filled portion is the indicator part, so
/// the fill always kept the firmware theme's blue on device (v1.2.3
/// blue and v1.2.4 white alike). Section backgrounds do reach the
/// object (property 28/29, as in h4_health_ui's cards), so a white
/// fill section over a dark track section gives the requested look.
/// Smaller than the stock bar (full 432 width, 12 high): a short
/// rounded pill, centered, in the same spot under the seconds text.
const BAR_WIDTH: i16 = 300;
const BAR_HEIGHT: i16 = 10;
const BAR_TRACK_RGB: u32 = 0x002A_2A32;
const BAR_FILL_RGB: u32 = 0x00FF_FFFF;

/// `struct canopus_ui_text_props_v1` from sdk/c/canopus_ui.h.
#[repr(C)]
struct UiTextPropsV1 {
    struct_size: u32,
    text: *const c_char,
    text_len: u32,
    style: u32,
}

/// Estimated rendered width of `text` at `font_px`, for centering a TEXT
/// node: Managed UI has no text-align, and host_layout gives an
/// auto-width label the full inner width with left-aligned glyphs, so a
/// centered line needs an explicit width close to the glyph width plus
/// `align = CENTER` (the vertical container then offsets the box by
/// (inner - width) / 2). Advances are per-mille of the font size,
/// calibrated against on-device photos: ASCII letters are about
/// 0.46 em and CJK about 0.92 em. Digits take a parameter because the
/// two sizes measured differently: at BODY 24 the 640 estimate centers
/// the remaining-seconds line correctly, while the 44 px code measured
/// a 40.5-photo-px digit pitch against the 432-wide bar (scale 1.545),
/// i.e. a 26.2 px advance, about 0.60 em — the 640 estimate made its
/// box ~12 px too wide and shifted the glyphs ~6 px left of center
/// (v1.2.4 photo). 600 (v1.2.5) overshot the other way on device, so
/// the code uses 618: its box is ~6 px wider than at 600, moving the
/// glyphs ~3 px back left, still ~11 px of slack over the measured
/// advance so the code cannot wrap and clip its first line the way
/// the old 16 px estimate at TITLE 28 did in v1.2.2. Capped
/// inside the 432-wide content area, where longer text wraps within
/// the centered box instead of overflowing.
fn estimated_text_width(text: &str, font_px: u32, digit_per_mille: u32) -> i16 {
    let advance = |per_mille: u32| ((font_px * per_mille + 500) / 1_000) as i32;
    let mut width: i32 = 6;
    for ch in text.chars() {
        width += match ch {
            ' ' => advance(300),
            '0'..='9' => advance(digit_per_mille),
            '@' => advance(920),
            '.' | ',' | ':' => advance(290),
            '·' => advance(500),
            // Steam Guard codes are uppercase/digits; capitals are wider
            // than the lowercase letters the 460 estimate fits.
            'A'..='Z' => advance(600),
            c if c.is_ascii() => advance(460),
            _ => advance(920),
        };
    }
    width.clamp(24, 408) as i16
}

#[repr(C)]
struct UiComponentPropsV1 {
    struct_size: u32,
    primary: *const c_char,
    primary_len: u32,
    secondary: *const c_char,
    secondary_len: u32,
    event_id: u32,
    flags: u32,
    value: i32,
    minimum: i32,
    maximum: i32,
    step: i32,
    resource_id: u32,
}

#[repr(C)]
struct UiLayoutV1 {
    width: i16,
    height: i16,
    min_width: i16,
    min_height: i16,
    max_width: i16,
    max_height: i16,
    margin_top: i16,
    margin_right: i16,
    margin_bottom: i16,
    margin_left: i16,
    padding_top: i16,
    padding_right: i16,
    padding_bottom: i16,
    padding_left: i16,
    gap: i16,
    axis: u8,
    align: u8,
    justify: u8,
    grow: u8,
    shrink: u8,
    reserved: [u8; 3],
}

impl UiLayoutV1 {
    /// `CANOPUS_UI_LAYOUT_DEFAULT`.
    const fn default() -> Self {
        Self {
            width: -1,
            height: -1,
            min_width: -1,
            min_height: -1,
            max_width: -1,
            max_height: -1,
            margin_top: 0,
            margin_right: 0,
            margin_bottom: 0,
            margin_left: 0,
            padding_top: 0,
            padding_right: 0,
            padding_bottom: 0,
            padding_left: 0,
            gap: 0,
            axis: 0,
            align: 0,
            justify: 0,
            grow: 0,
            shrink: 1,
            reserved: [0; 3],
        }
    }

    /// Default layout with an explicit size, centered.
    const fn centered(width: i16, height: i16) -> Self {
        let mut layout = Self::default();
        layout.width = width;
        layout.height = height;
        layout.align = UI_ALIGN_CENTER;
        layout
    }
}

/// `struct canopus_ui_style_v1` from sdk/c/canopus_ui.h; the Rust ABI
/// crate does not bind it yet. Only `corner_radius` is set (for the
/// remaining-time bar); the rest stays `CANOPUS_UI_STYLE_DEFAULT`.
#[repr(C)]
struct UiStyleV1 {
    variant: u16,
    text_style: u16,
    foreground: u16,
    background: u16,
    accent: u16,
    border_color: u16,
    corner_radius: i16,
    border_width: i16,
    opacity: u16,
    reserved: u16,
}

impl UiStyleV1 {
    /// Transparent background (the list action row inside its card).
    const fn transparent() -> Self {
        let mut style = Self::rounded(-1);
        style.background = UI_COLOR_TRANSPARENT;
        style
    }

    const fn rounded(corner_radius: i16) -> Self {
        Self {
            variant: 0,
            text_style: 0,
            foreground: 0,
            background: 0,
            accent: 0,
            border_color: 0,
            corner_radius,
            border_width: -1,
            opacity: 0,
            reserved: 0,
        }
    }
}

/// Firmware `clock_gettime` from the verified o65m symbol pack, via the
/// generated target crate (same binding the removed Aeris backend used).
fn firmware_unix_ms() -> Option<u64> {
    let mut time = canopus_target_generated::stock_timespec_t {
        tv_sec: -1,
        tv_nsec: 0,
    };
    let function: unsafe extern "C" fn(
        u32,
        *mut canopus_target_generated::stock_timespec_t,
    ) -> i32 = unsafe {
        core::mem::transmute(canopus_target_generated::CANOPUS_FW_CLOCK_GETTIME_CALLABLE)
    };
    if unsafe { function(CLOCK_REALTIME, &mut time) } != 0
        || !(0..1_000_000_000).contains(&time.tv_nsec)
    {
        return None;
    }
    let seconds = u64::try_from(time.tv_sec).ok()?;
    if !(MIN_UNIX_MS / 1_000..MAX_UNIX_MS / 1_000).contains(&seconds) {
        return None;
    }
    Some(seconds * 1_000 + time.tv_nsec as u64 / 1_000_000)
}

struct Clock {
    last: Option<u32>,
    millis: u64,
}

impl Clock {
    const fn new() -> Self {
        Self {
            last: None,
            millis: 0,
        }
    }

    fn observe(&mut self, ticks: u32) -> u64 {
        if let Some(last) = self.last.replace(ticks) {
            self.millis += u64::from(ticks.wrapping_sub(last));
        }
        self.millis
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Detail(usize),
    DeleteConfirm(usize),
    About,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    None,
    DeleteFailed,
}

/// Scratch text for one tree build. The tree builder copies strings into
/// its own arena, but keeping every row's text alive until `tree_commit`
/// costs only BSS and removes any doubt about copy timing.
struct TextArena {
    bufs: [[u8; 104]; 40],
    lens: [u8; 40],
    next: usize,
}

impl TextArena {
    const fn new() -> Self {
        Self {
            bufs: [[0; 104]; 40],
            lens: [0; 40],
            next: 0,
        }
    }

    fn reset(&mut self) {
        self.next = 0;
    }

    /// Copies `text` (truncated on a char boundary) and returns a
    /// pointer/length pair valid until the next `reset`.
    fn put(&mut self, text: &str) -> (*const c_char, u32) {
        let slot = self.next.min(self.bufs.len() - 1);
        self.next = slot + 1;
        let mut len = text.len().min(self.bufs[slot].len());
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        self.bufs[slot][..len].copy_from_slice(&text.as_bytes()[..len]);
        self.lens[slot] = len as u8;
        (self.bufs[slot].as_ptr().cast(), len as u32)
    }

    fn put_fmt(&mut self, args: core::fmt::Arguments<'_>) -> (*const c_char, u32) {
        let mut buf = heapless::String::<104>::new();
        let _ = buf.write_fmt(args);
        self.put(&buf)
    }
}

struct State {
    context: *const ContextV1,
    ui_ctx: *mut c_void,
    timer: i32,
    expiry_timer: i32,
    visible: bool,
    registered: bool,
    storage_error: bool,
    page: Page,
    home_page: usize,
    notice: Notice,
    last_signature: Option<u64>,
    /// Detail-page provider icon presence, refreshed on open/sync/page
    /// change (not per tick: the check reads the icon file).
    icon_present: bool,
    /// Per-entry home-list icon presence (bit per vault index), same
    /// refresh points as `icon_present`.
    home_icons: u32,
    /// Last observed 30 s period index while visible, for the
    /// super-island refresh toast. `None` until the first tick after
    /// opening, so opening the app never toasts.
    last_period: Option<u64>,
    /// Super-island refresh toast switch (settings page), persisted
    /// in the module data directory; default off.
    pill_enabled: bool,
    /// Switch flipped since the last settings save. The toggle event
    /// only flips state and redraws; the file write is deferred to
    /// the next tick (or pause/close) so no filesystem work blocks
    /// the native switch slide animation on the UI thread.
    pill_dirty: bool,
    clock: Clock,
    receiver: SyncReceiver,
    icon_upload: Option<Upload>,
    text: TextArena,
}

impl State {
    const fn new() -> Self {
        Self {
            context: null(),
            ui_ctx: null_mut(),
            timer: -1,
            expiry_timer: -1,
            visible: false,
            registered: false,
            storage_error: false,
            page: Page::Home,
            home_page: 0,
            notice: Notice::None,
            last_signature: None,
            icon_present: false,
            home_icons: 0,
            last_period: None,
            pill_enabled: false,
            pill_dirty: false,
            clock: Clock::new(),
            receiver: SyncReceiver::new(),
            icon_upload: None,
            text: TextArena::new(),
        }
    }

    fn unix_ms(&mut self, time: &CanopusTimeObj) -> Option<u64> {
        let monotonic = self
            .clock
            .observe(unsafe { (time.monotonic_ms)(self.context) });
        self.receiver.unix_ms(monotonic).or_else(firmware_unix_ms)
    }

    /// Everything the current page displays, hashed. A tick redraws only
    /// when this changes, so static pages never redraw and the countdown
    /// pages redraw at most once per second.
    fn signature(&self, unix_ms: Option<u64>) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let (page_tag, selected) = match self.page {
            Page::Home => (0, self.home_page),
            Page::Detail(index) => (1, index),
            Page::DeleteConfirm(index) => (2, index),
            Page::About => (3, 0),
            Page::Settings => (4, 0),
        };
        mix(page_tag);
        mix(selected as u64);
        mix(u64::from(self.receiver.revision()));
        mix(self.receiver.vault().len() as u64);
        mix(u64::from(self.storage_error));
        mix(u64::from(self.receiver.transaction_activity_ms().is_some()));
        mix(self.notice as u64);
        mix(u64::from(self.icon_present));
        mix(u64::from(self.home_icons));
        mix(u64::from(self.pill_enabled));
        // Codes and countdowns derive from the wall-clock second; static
        // pages and an empty list do not depend on it.
        let time_dependent = matches!(self.page, Page::Home | Page::Detail(_))
            && !self.receiver.vault().is_empty();
        if time_dependent {
            mix(unix_ms.map_or(u64::MAX, |ms| ms / 1_000));
        }
        hash
    }

    fn refresh_icon_presence(&mut self) {
        let cached = |state: &State, entry: &Entry| {
            icons::cached(
                state.context.cast(),
                &bandtotp_core::icons::path(entry.issuer.as_str()),
            )
        };
        // Home-list icons: check each distinct issuer once (entries
        // sharing a provider share one icon file).
        let mut home_icons: u32 = 0;
        let mut checked: heapless::Vec<[u8; 43], { bandtotp_core::MAX_ENTRIES }> =
            heapless::Vec::new();
        let mut present: heapless::Vec<bool, { bandtotp_core::MAX_ENTRIES }> =
            heapless::Vec::new();
        for (index, entry) in self.receiver.vault().iter().enumerate() {
            let path = bandtotp_core::icons::path(entry.issuer.as_str());
            let has = match checked.iter().position(|seen| *seen == path) {
                Some(slot) => present[slot],
                None => {
                    let has = icons::cached(self.context.cast(), &path);
                    let _ = checked.push(path);
                    let _ = present.push(has);
                    has
                }
            };
            if has {
                home_icons |= 1u32 << index;
            }
        }
        self.home_icons = home_icons;
        self.icon_present = match self.page {
            Page::Detail(index) => self
                .receiver
                .vault()
                .get(index)
                .is_some_and(|entry| cached(self, entry)),
            _ => false,
        };
        // Clamp the home page in case a sync shrank the vault.
        let count = self.receiver.vault().len();
        let pages = count.div_ceil(PAGE_SIZE).max(1);
        self.home_page = self.home_page.min(pages - 1);
    }

    /// Persists a pending switch flip. Called from the 1 s tick and
    /// on pause/close, never from the toggle event itself: the host
    /// dispatches VALUE_CHANGED synchronously while the native
    /// switch is sliding, so filesystem work there stalls the
    /// animation (v1.3.2 also re-read every provider icon file in
    /// the same handler, which was the visible hitch).
    fn flush_pill_setting(&mut self) {
        if self.pill_dirty {
            self.pill_dirty = false;
            let _ = storage::save_pill_enabled(self.context.cast(), self.pill_enabled);
        }
    }

    /// Redraws if visible and the displayed content changed since the
    /// last commit. `force` is for page transitions and first open.
    fn render(&mut self, force: bool) -> i32 {
        if !self.visible || self.context.is_null() || self.ui_ctx.is_null() {
            return UI_OK;
        }
        let Some(time) = time(self.context) else {
            return -38;
        };
        // A sync may have shrunk the vault under the open page.
        if let Page::Detail(index) | Page::DeleteConfirm(index) = self.page {
            if index >= self.receiver.vault().len() {
                self.page = Page::Home;
            }
        }
        let unix_ms = self.unix_ms(time);
        let signature = self.signature(unix_ms);
        if !force && self.last_signature == Some(signature) {
            return UI_OK;
        }
        let rc = build_tree(self, unix_ms);
        if rc == UI_OK {
            self.last_signature = Some(signature);
        }
        rc
    }
}

struct UiOwner(RefCell<State>);

/// The Supervisor dispatches module callbacks, Connect delivery, and timers
/// on the same UI owner that runs the Managed UI callbacks.
unsafe impl Sync for UiOwner {}

static STATE: UiOwner = UiOwner(RefCell::new(State::new()));

fn with_state<T>(action: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE
        .0
        .try_borrow_mut()
        .ok()
        .map(|mut state| action(&mut state))
}

fn time(ctx: *const ContextV1) -> Option<&'static CanopusTimeObj> {
    if !unsafe { services_has(ctx, SVC_TIME, 1) } {
        return None;
    }
    unsafe { (*ctx.cast::<CanopusContext>()).time.as_ref() }
}

fn truncate_bytes(text: &str, max: usize) -> &str {
    let mut len = text.len().min(max);
    while !text.is_char_boundary(len) {
        len -= 1;
    }
    &text[..len]
}

fn entry_title(entry: &Entry) -> &str {
    if entry.issuer.trim().is_empty() {
        entry.account.as_str()
    } else {
        entry.issuer.as_str()
    }
}

/// Account as shown in the home list: some issuers sync the account
/// as `Issuer:account` (e.g. `Microsoft:user@example.com`), which
/// duplicates the issuer line above it, so the list shows only the
/// part after the issuer prefix. Display-only; stored/synced data
/// and the detail page keep the full account string.
fn display_account(entry: &Entry) -> &str {
    let account = entry.account.as_str();
    let issuer = entry.issuer.trim();
    if let Some((prefix, rest)) = account.split_once(':') {
        if !issuer.is_empty() && prefix.trim().eq_ignore_ascii_case(issuer) && !rest.is_empty() {
            return rest;
        }
    }
    account
}

fn grouped_code(entry: &Entry, unix_ms: Option<u64>) -> heapless::String<16> {
    let mut out = heapless::String::new();
    let Some(ms) = unix_ms else {
        let _ = out.push_str("------");
        return out;
    };
    match entry.code(ms / 1_000) {
        Ok(code) if code.len() == 6 || code.len() == 8 => {
            let half = code.len() / 2;
            let _ = write!(out, "{} {}", &code[..half], &code[half..]);
        }
        Ok(code) => {
            let _ = out.push_str(&code);
        }
        Err(_) => {
            let _ = out.push_str("------");
        }
    }
    out
}

fn remaining_seconds(entry: &Entry, unix_ms: u64) -> u64 {
    let period = u64::from(entry.period.max(1));
    period - (unix_ms / 1_000) % period
}

/// Stable per-entry image resource id (nonzero), so the host only reloads
/// the icon when the entry itself changes, not on every countdown redraw.
fn icon_resource_id(issuer: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in issuer.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash | 1
}

struct TreeBuilder<'a> {
    state: &'a mut State,
    ui: &'a canopus_abi::CanopusUiObj,
    tree: *mut c_void,
    key: u32,
    rc: i32,
    /// Backend capabilities declared by the running Supervisor's UI host.
    caps: u32,
}

impl TreeBuilder<'_> {
    fn next_key(&mut self) -> u32 {
        self.key += 1;
        self.key
    }

    fn page(&mut self, title: &str) {
        if self.rc != UI_OK {
            return;
        }
        let (ptr, len) = self.state.text.put(title);
        let props = UiNavigationPagePropsV1 {
            struct_size: size_of::<UiNavigationPagePropsV1>() as u32,
            title: ptr,
            title_len: len,
        };
        let key = self.next_key();
        self.rc = unsafe {
            (self.ui.navigation_page)(self.tree, key, &props as *const _ as *const c_void)
        };
    }

    fn section(&mut self, title: &str) -> u32 {
        if self.rc != UI_OK {
            return 0;
        }
        let (ptr, len) = self.state.text.put(title);
        let props = UiSectionPropsV1 {
            struct_size: size_of::<UiSectionPropsV1>() as u32,
            title: ptr,
            title_len: len,
        };
        let key = self.next_key();
        self.rc =
            unsafe { (self.ui.section)(self.tree, key, &props as *const _ as *const c_void) };
        key
    }

    fn set_layout(&mut self, key: u32, layout: &UiLayoutV1) {
        if self.rc != UI_OK || key == 0 {
            return;
        }
        let _ = unsafe {
            (self.ui.node_set_layout)(self.tree, key, layout as *const _ as *const c_void)
        };
    }


    fn status(&mut self, label: &str, value: &str) {
        if self.rc != UI_OK {
            return;
        }
        let (label_ptr, label_len) = self.state.text.put(label);
        let (value_ptr, value_len) = self.state.text.put(value);
        let props = UiStatusRowPropsV1 {
            struct_size: size_of::<UiStatusRowPropsV1>() as u32,
            label: label_ptr,
            label_len,
            value: value_ptr,
            value_len,
        };
        let key = self.next_key();
        self.rc =
            unsafe { (self.ui.status_row)(self.tree, key, &props as *const _ as *const c_void) };
    }

    fn status_fmt(&mut self, label: &str, value: core::fmt::Arguments<'_>) {
        if self.rc != UI_OK {
            return;
        }
        let mut buf = heapless::String::<104>::new();
        let _ = buf.write_fmt(value);
        self.status(label, &buf);
    }

    fn set_visual(&mut self, key: u32, visual: &UiVisualV1) {
        if self.rc != UI_OK || key == 0 {
            return;
        }
        let _ = unsafe { (self.ui.node_set_visual)(self.tree, key, visual) };
    }

    fn set_style(&mut self, key: u32, style: &UiStyleV1) {
        if self.rc != UI_OK || key == 0 {
            return;
        }
        let _ = unsafe {
            (self.ui.node_set_style)(self.tree, key, style as *const _ as *const c_void)
        };
    }

    /// One horizontally centered text line (detail page). See
    /// `estimated_text_width` for why the width is explicit.
    fn centered_text(&mut self, text: &str, style: u32) {
        self.centered_text_digits(text, style, 640, 0);
    }

    /// `slack` widens the box beyond the estimate so glyphs wider than
    /// estimated cannot wrap, without moving them: host_layout puts a
    /// centered box at `margin_left + (inner - width - margin_left) / 2`,
    /// so widening by `slack` and setting `margin_left = slack` leaves
    /// the glyph origin exactly where the un-slackened box put it.
    fn centered_text_digits(
        &mut self,
        text: &str,
        style: u32,
        digit_per_mille: u32,
        slack: i16,
    ) {
        self.centered_text_spaced(text, style, digit_per_mille, slack, 0);
    }

    /// `margin_top` adds breathing room above the line (detail page:
    /// account line and remaining-seconds line sat on top of each
    /// other on device).
    fn centered_text_spaced(
        &mut self,
        text: &str,
        style: u32,
        digit_per_mille: u32,
        slack: i16,
        margin_top: i16,
    ) {
        if self.rc != UI_OK {
            return;
        }
        let (ptr, len) = self.state.text.put(text);
        let props = UiTextPropsV1 {
            struct_size: size_of::<UiTextPropsV1>() as u32,
            text: ptr,
            text_len: len,
            style,
        };
        let key = self.next_key();
        self.rc =
            unsafe { (self.ui.text)(self.tree, key, &props as *const _ as *const c_void) };
        let font_px = if style == UI_TEXT_TITLE {
            UI_FONT_TITLE_PX
        } else {
            UI_FONT_BODY_PX
        };
        let width = estimated_text_width(text, font_px, digit_per_mille);
        // Keep width + 2*slack inside the content area even for very
        // long custom periods.
        let slack = slack.min(((420 - width) / 2).max(0));
        let mut layout = UiLayoutV1::centered(width + slack, -1);
        layout.margin_left = slack;
        layout.margin_top = margin_top;
        self.set_layout(key, &layout);
    }

    /// The verification code, enlarged: `CODE_FONT_PX` via
    /// `visual.font_px` when the host declares CAP_FONT, otherwise the
    /// TITLE style. The explicit width follows the same estimate either
    /// way, so the code stays on one centered line and does not jump
    /// sideways on countdown redraws (digit advances are tabular).
    fn centered_code(&mut self, text: &str) {
        if self.caps & UI_CAP_FONT == 0 {
            self.centered_text_digits(text, UI_TEXT_TITLE, 618, 0);
            return;
        }
        if self.rc != UI_OK {
            return;
        }
        let (ptr, len) = self.state.text.put(text);
        let props = UiTextPropsV1 {
            struct_size: size_of::<UiTextPropsV1>() as u32,
            text: ptr,
            text_len: len,
            style: UI_TEXT_TITLE,
        };
        let key = self.next_key();
        self.rc =
            unsafe { (self.ui.text)(self.tree, key, &props as *const _ as *const c_void) };
        let visual = UiVisualV1 {
            font_px: CODE_FONT_PX,
            ..UiVisualV1::default()
        };
        self.set_visual(key, &visual);
        let width = estimated_text_width(text, u32::from(CODE_FONT_PX), 618);
        self.set_layout(key, &UiLayoutV1::centered(width, -1));
    }

    /// Remaining-time bar: a dark track section with a white fill
    /// section nested inside, `BAR_WIDTH` x `BAR_HEIGHT`, pill radius.
    /// See the `BAR_*` constants for why this is not a PROGRESS node.
    /// The fill width follows remaining/period and updates on the
    /// existing per-second signature redraw; it never drops below the
    /// bar height, so the pill cap stays round near expiry (remaining
    /// is at least 1 s, but a long custom period would otherwise round
    /// the fill to a sliver or zero).
    fn remaining_bar(&mut self, remaining: u64, period: u32) {
        if self.rc != UI_OK {
            return;
        }
        let period = u64::from(period.max(1));
        let fill = (u64::from(BAR_WIDTH as u16) * remaining.min(period) / period) as i16;
        let fill = fill.clamp(BAR_HEIGHT, BAR_WIDTH);
        let track = self.section("");
        self.set_layout(track, &UiLayoutV1::centered(BAR_WIDTH, BAR_HEIGHT));
        self.set_style(track, &UiStyleV1::rounded(BAR_HEIGHT / 2));
        self.set_visual(
            track,
            &UiVisualV1 {
                flags: UI_VISUAL_FLAG_BACKGROUND_RGB,
                background_rgb: BAR_TRACK_RGB,
                ..UiVisualV1::default()
            },
        );
        let fill_key = self.section("");
        // Explicit START: an AUTO align would inherit the track's
        // CENTER and center the fill instead of left-anchoring it.
        let mut fill_layout = UiLayoutV1::default();
        fill_layout.width = fill;
        fill_layout.height = BAR_HEIGHT;
        fill_layout.align = UI_ALIGN_START;
        self.set_layout(fill_key, &fill_layout);
        self.set_style(fill_key, &UiStyleV1::rounded(BAR_HEIGHT / 2));
        self.set_visual(
            fill_key,
            &UiVisualV1 {
                flags: UI_VISUAL_FLAG_BACKGROUND_RGB,
                background_rgb: BAR_FILL_RGB,
                ..UiVisualV1::default()
            },
        );
        self.end();
        self.end();
    }

    fn centered_text_fmt(
        &mut self,
        style: u32,
        slack: i16,
        margin_top: i16,
        value: core::fmt::Arguments<'_>,
    ) {
        if self.rc != UI_OK {
            return;
        }
        let mut buf = heapless::String::<104>::new();
        let _ = buf.write_fmt(value);
        self.centered_text_spaced(&buf, style, 640, slack, margin_top);
    }

    fn action(&mut self, label: &str, detail: &str, event_id: u32) -> u32 {
        if self.rc != UI_OK {
            return 0;
        }
        let (label_ptr, label_len) = self.state.text.put(label);
        let (detail_ptr, detail_len) = self.state.text.put(detail);
        let props = UiActionRowPropsV1 {
            struct_size: size_of::<UiActionRowPropsV1>() as u32,
            label: label_ptr,
            label_len,
            detail: detail_ptr,
            detail_len,
            event_id,
            enabled: 1,
        };
        let key = self.next_key();
        self.rc =
            unsafe { (self.ui.action_row)(self.tree, key, &props as *const _ as *const c_void) };
        key
    }

    fn action_fmt(
        &mut self,
        label: &str,
        detail: core::fmt::Arguments<'_>,
        event_id: u32,
    ) {
        if self.rc != UI_OK {
            return;
        }
        let mut buf = heapless::String::<104>::new();
        let _ = buf.write_fmt(detail);
        self.action(label, &buf, event_id);
    }

    /// Stock switch row (o65m_core settings-page precedent): label,
    /// detail line under it, blue switch on the trailing edge. Taps
    /// arrive as UI_EVENT_VALUE_CHANGED with `event_id`.
    fn switch_row(&mut self, label: &str, detail: &str, event_id: u32, checked: bool) {
        if self.rc != UI_OK {
            return;
        }
        let (label_ptr, label_len) = self.state.text.put(label);
        let (detail_ptr, detail_len) = self.state.text.put(detail);
        let props = UiSwitchRowPropsV1 {
            struct_size: size_of::<UiSwitchRowPropsV1>() as u32,
            label: label_ptr,
            label_len,
            detail: detail_ptr,
            detail_len,
            event_id,
            checked: u32::from(checked),
            enabled: 1,
        };
        let key = self.next_key();
        self.rc =
            unsafe { (self.ui.switch_row)(self.tree, key, &props as *const _ as *const c_void) };
    }

    /// One home-list entry: a rounded card section holding the 52x52
    /// provider icon (or a same-size spacer when the icon has not
    /// synced) and the issuer/account action row inside the same box.
    /// No code in the list; tapping the row opens the detail page.
    fn entry_row(&mut self, entry: &Entry, index: usize, title: &str, detail: &str) {
        if self.rc != UI_OK {
            return;
        }
        let row = self.section("");
        let mut layout = UiLayoutV1::default();
        layout.axis = UI_AXIS_HORIZONTAL;
        layout.gap = LIST_ROW_GAP;
        layout.align = UI_ALIGN_CENTER;
        layout.width = LIST_CARD_WIDTH;
        layout.padding_left = LIST_CARD_PADDING;
        layout.padding_right = LIST_CARD_PADDING;
        self.set_layout(row, &layout);
        self.set_style(row, &UiStyleV1::rounded(LIST_CARD_RADIUS));
        self.set_visual(
            row,
            &UiVisualV1 {
                flags: UI_VISUAL_FLAG_BACKGROUND_RGB,
                background_rgb: LIST_CARD_RGB,
                ..UiVisualV1::default()
            },
        );
        if self.state.home_icons & (1u32 << index) != 0 {
            self.icon_node(entry, LIST_ICON_SIZE);
        } else {
            let spacer = self.section("");
            let mut spacer_layout = UiLayoutV1::default();
            spacer_layout.width = LIST_ICON_SIZE;
            spacer_layout.height = LIST_ICON_SIZE;
            spacer_layout.align = UI_ALIGN_CENTER;
            self.set_layout(spacer, &spacer_layout);
            self.end();
        }
        let key = self.action(title, detail, EV_ENTRY_BASE + index as u32);
        // Transparent so the card section behind is the only box.
        self.set_style(key, &UiStyleV1::transparent());
        let mut action_layout = UiLayoutV1::default();
        action_layout.width = LIST_ROW_WIDTH;
        action_layout.align = UI_ALIGN_CENTER;
        self.set_layout(key, &action_layout);
        self.end();
    }

    /// Provider icon synced by the AstroBox plugin: a 52x52 LVGL `.bin`
    /// in the module data directory. The caller checks the file is cached
    /// first; `resource_id` is stable per issuer so the host does not
    /// reload the image on countdown redraws.
    fn icon_node(&mut self, entry: &Entry, size: i16) {
        if self.rc != UI_OK {
            return;
        }
        let path = bandtotp_core::icons::path(entry.issuer.as_str());
        let (ptr, len) = self.state.text.put_fmt(format_args!(
            "/data/canopus/m.bandauth/{}",
            icons::filename(&path)
        ));
        let props = UiComponentPropsV1 {
            struct_size: size_of::<UiComponentPropsV1>() as u32,
            primary: ptr,
            primary_len: len,
            secondary: c"".as_ptr(),
            secondary_len: 0,
            event_id: 0,
            flags: UI_NODE_FLAG_VISIBLE,
            value: 0,
            minimum: 0,
            maximum: 0,
            step: 0,
            resource_id: icon_resource_id(entry.issuer.as_str()),
        };
        let key = self.next_key();
        self.rc = unsafe {
            (self.ui.component)(self.tree, key, UI_NODE_IMAGE, &props as *const _ as *const c_void)
        };
        self.set_layout(key, &UiLayoutV1::centered(size, size));
    }

    /// Detail-page icon at 80x80, like sleep-h4's hero image.
    fn entry_icon(&mut self, entry: &Entry) {
        if self.state.icon_present {
            self.icon_node(entry, 80);
        }
    }


    fn end(&mut self) {
        if self.rc != UI_OK {
            return;
        }
        self.rc = unsafe { (self.ui.end)(self.tree) };
    }
}

fn build_tree(state: &mut State, unix_ms: Option<u64>) -> i32 {
    let context = state.context.cast::<CanopusContext>();
    let Some(context_ref) = (unsafe { context.as_ref() }) else {
        return -22;
    };
    if context_ref.ui.is_null() {
        return -38;
    }
    let ui = unsafe { &*context_ref.ui };
    let mut tree: *mut c_void = null_mut();
    let rc = unsafe { (ui.tree_begin)(state.ui_ctx, &mut tree) };
    if rc != UI_OK {
        return rc;
    }
    state.text.reset();
    let caps = unsafe { (ui.capabilities)(state.ui_ctx.cast_const()) };
    let mut builder = TreeBuilder {
        state,
        ui,
        tree,
        key: 0,
        rc: UI_OK,
        caps,
    };
    match builder.state.page {
        Page::Home => build_home(&mut builder, unix_ms),
        Page::Detail(index) => build_detail(&mut builder, index, unix_ms),
        Page::DeleteConfirm(index) => build_delete_confirm(&mut builder, index),
        Page::About => build_about(&mut builder),
        Page::Settings => build_settings(&mut builder),
    }
    if builder.rc != UI_OK {
        let rc = builder.rc;
        unsafe { (ui.tree_abort)(tree) };
        return rc;
    }
    unsafe { (ui.tree_commit)(tree) }
}

fn build_home(builder: &mut TreeBuilder<'_>, unix_ms: Option<u64>) {
    builder.page("BandAuth");
    builder.section("验证码");
    let state = &builder.state;
    let count = state.receiver.vault().len();
    if state.storage_error {
        builder.status("状态", "存储读取失败");
    } else if state.receiver.transaction_activity_ms().is_some() {
        builder.status("状态", "正在同步…");
    } else if count == 0 {
        builder.status("暂无条目", "在 AstroBox 里导入");
    } else if let Some(ms) = unix_ms {
        let soonest = builder
            .state
            .receiver
            .vault()
            .iter()
            .map(|entry| remaining_seconds(entry, ms))
            .min()
            .unwrap_or(0);
        builder.status_fmt(
            "状态",
            format_args!("{count} 条 · {soonest} 秒后刷新"),
        );
        // Same self-drawn white pill bar as the detail page, over the
        // common 30 s period; refills when the codes refresh.
        builder.remaining_bar(soonest, HOME_PERIOD_SECS);
    } else {
        builder.status_fmt("状态", format_args!("{count} 条 · 时间未同步"));
    }
    if builder.state.notice == Notice::DeleteFailed {
        builder.status("提示", "删除失败，请重试");
    }

    let pages = count.div_ceil(PAGE_SIZE).max(1);
    let home_page = builder.state.home_page.min(pages - 1);
    builder.state.home_page = home_page;
    let start = home_page * PAGE_SIZE;
    for index in start..(start + PAGE_SIZE).min(count) {
        // Copy the row text out of the vault before borrowing the arena.
        // Title/detail are capped so a full page of long issuer/account
        // names (plus icon paths) stays inside the 1536-byte string
        // arena; the row itself ellipsizes what does not fit its width.
        let (entry, title, detail) = {
            let entry = builder.state.receiver.vault()[index].clone();
            let mut title = heapless::String::<48>::new();
            let _ = title.push_str(truncate_bytes(entry_title(&entry), 40));
            let mut detail = heapless::String::<72>::new();
            if !entry.account.trim().is_empty() && !entry.issuer.trim().is_empty() {
                let _ = detail.push_str(truncate_bytes(display_account(&entry), 60));
            }
            (entry, title, detail)
        };
        builder.entry_row(&entry, index, &title, &detail);
    }
    builder.end();

    builder.section("更多");
    if pages > 1 {
        if home_page > 0 {
            builder.action_fmt(
                "上一页",
                format_args!("第 {} / {} 页", home_page + 1, pages),
                EV_PREV_PAGE,
            );
        }
        if home_page + 1 < pages {
            builder.action_fmt(
                "下一页",
                format_args!("第 {} / {} 页", home_page + 1, pages),
                EV_NEXT_PAGE,
            );
        }
    }
    builder.action("设置", "点击进入设置", EV_SETTINGS);
    builder.action("关于", concat!("版本 ", env!("CARGO_PKG_VERSION")), EV_ABOUT);
    builder.end();
    builder.end();
}

fn build_detail(builder: &mut TreeBuilder<'_>, index: usize, unix_ms: Option<u64>) {
    let Some(entry) = builder.state.receiver.vault().get(index).cloned() else {
        builder.page("BandAuth");
        builder.section("验证码");
        builder.status("条目不存在", "可能已被同步删除");
        builder.end();
        builder.end();
        return;
    };
    builder.page(entry_title(&entry));
    // Untitled sections: the page title already names the entry, and a
    // section heading would sit at the left edge above centered text.
    builder.section("");
    builder.entry_icon(&entry);
    builder.centered_text("验证码", UI_TEXT_BODY);
    builder.centered_code(&grouped_code(&entry, unix_ms));
    if !entry.account.trim().is_empty() {
        builder.centered_text(
            truncate_bytes(entry.account.as_str(), 72),
            UI_TEXT_BODY,
        );
    }
    match unix_ms {
        Some(ms) => {
            let remaining = remaining_seconds(&entry, ms);
            // Slack: this CJK-heavy line's real advances exceed the
            // estimate (CJK is a full 24 px, not 0.92 em), and wide
            // digits (2, 9) pushed the last character onto a second
            // line at 20+ seconds remaining on device (v1.2.5 photo),
            // while 14 s still fit. 36 px of slack covers the CJK
            // underestimate (~12 px) plus digit variance for any
            // remaining/period digit count; margin compensation in
            // centered_text_digits keeps the line visually centered
            // and its center stable across the countdown.
            builder.centered_text_fmt(
                UI_TEXT_BODY,
                36,
                12,
                format_args!("剩余 {} 秒 / {} 秒周期", remaining, entry.period),
            );
            builder.remaining_bar(remaining, u32::from(entry.period));
        }
        None => builder.centered_text_spaced("剩余 · 时间未同步", UI_TEXT_BODY, 640, 0, 12),
    }
    let kind = match entry.algorithm {
        Algorithm::Steam => "Steam Guard",
        Algorithm::Sha1 => "TOTP · SHA-1",
        Algorithm::Sha256 => "TOTP · SHA-256",
        Algorithm::Sha512 => "TOTP · SHA-512",
    };
    // Type stays a stock status row, as before the centered-text change.
    builder.status("类型", kind);
    if builder.state.notice == Notice::DeleteFailed {
        builder.centered_text("删除失败，请重试", UI_TEXT_BODY);
    }
    builder.end();
    builder.section("");
    builder.action("删除此条目", "", EV_DELETE);
    builder.end();
    builder.end();
}

fn build_delete_confirm(builder: &mut TreeBuilder<'_>, index: usize) {
    builder.page("删除条目");
    builder.section("确认删除");
    if let Some(entry) = builder.state.receiver.vault().get(index).cloned() {
        builder.status(entry_title(&entry), entry.account.as_str());
    }
    builder.status("注意", "删除后无法恢复");
    builder.action("确认删除", "", EV_CONFIRM_DELETE);
    builder.action("取消", "", EV_CANCEL_DELETE);
    builder.end();
    builder.end();
}

fn build_about(builder: &mut TreeBuilder<'_>) {
    builder.page("关于");
    builder.section("BandAuth");
    builder.status("版本", env!("CARGO_PKG_VERSION"));
    let count = builder.state.receiver.vault().len();
    builder.status_fmt("条目", format_args!("{count} / {MAX_ENTRIES} 条"));
    builder.status("管理", "AstroBox 插件导入");
    builder.status("存储", "密钥明文保存在手表");
    builder.status("开发者", "其核（qihe114514）");
    builder.status("特别感谢", "安龙");
    builder.status("项目移植", "FedruaryXD");
    builder.end();
    builder.end();
}

fn build_settings(builder: &mut TreeBuilder<'_>) {
    builder.page("设置");
    builder.section("功能开关");
    let enabled = builder.state.pill_enabled;
    builder.switch_row(
        "超级岛刷新提示",
        // Short state line: the long form truncated on watch.
        if enabled { "已开启" } else { "已关闭" },
        EV_PILL_TOGGLE,
        enabled,
    );
    builder.end();
    builder.end();
}

extern "C" fn prepare(ctx: *const ContextV1) -> i32 {
    if time(ctx).is_none() || !unsafe { services_has(ctx, SVC_FS, 1) } {
        return -38;
    }
    0
}

extern "C" fn activate(ctx: *const ContextV1) -> i32 {
    let Some(time) = time(ctx) else { return -38 };
    let context = ctx.cast::<CanopusContext>();
    let sync_available = unsafe { services_has(ctx, SVC_CONNECT, 1) };
    with_state(|state| {
        if !state.context.is_null() {
            return -16;
        }
        // Created stopped: the 1 s tick runs only while the page is open.
        let timer = unsafe { (time.timer_create)(ctx, TICK_MS, 1, tick, null_mut()) };
        if timer < 0 {
            return timer;
        }
        let expiry_timer = if sync_available {
            let expiry_timer = unsafe {
                (time.timer_create)(
                    ctx,
                    TRANSACTION_TIMEOUT_MS as u32,
                    0,
                    expire_sync,
                    null_mut(),
                )
            };
            if expiry_timer < 0 {
                unsafe { (time.timer_destroy)(ctx, timer) };
                return expiry_timer;
            }
            expiry_timer
        } else {
            -1
        };
        state.receiver.reset_session();
        state.icon_upload = None;
        state.storage_error = !state
            .receiver
            .load(|vault| storage::load(context, vault).is_ok());
        state.pill_enabled = storage::load_pill_enabled(context);
        state.context = ctx;
        state.timer = timer;
        state.expiry_timer = expiry_timer;
        state.clock = Clock::new();
        state.page = Page::Home;
        state.home_page = 0;
        state.visible = false;
        state.last_period = None;
        state.ui_ctx = null_mut();
        state.last_signature = None;
        if sync_available {
            if let Err(error) = connect::listen(context, receive, null_mut()) {
                teardown(state, time);
                return error;
            }
        }
        // The Supervisor can activate a module without calling prepare, so
        // all initialization (including UI registration) happens here.
        // Order matches sleep-h4-o65m: set_entry first, then launcher.
        let context_ref = unsafe { &*context };
        if context_ref.ui.is_null() {
            if sync_available {
                let _ = connect::unlisten(context);
            }
            teardown(state, time);
            return -38;
        }
        let rc = unsafe { ((*context_ref.ui).set_entry)(ctx, &UI_ENTRY) };
        if rc != 0 {
            if sync_available {
                let _ = connect::unlisten(context);
            }
            teardown(state, time);
            return rc;
        }
        // Home-screen entry: Managed UI mode (pages = NULL, page_count = 0)
        // with the bundled BandAuth launcher icon. Registration failure
        // (busy slots, changed definition returning ERR_BUSY until reboot,
        // older Supervisor) is not fatal, matching sleep-h4-o65m.
        if unsafe { services_has(ctx, SVC_LAUNCHER, 1) } && !context_ref.launcher.is_null() {
            let entry = AppEntryV1 {
                struct_size: size_of::<AppEntryV1>() as u32,
                label: APP_NAME.as_ptr(),
                icon: LAUNCHER_ICON.as_ptr(),
                pages: null(),
                page_count: 0,
            };
            let result = unsafe { ((*context_ref.launcher).register_app)(ctx, &entry) };
            state.registered = result >= 0;
        }
        0
    })
    .unwrap_or(-16)
}

/// Releases timers and resets session state; caller unlistens Connect and
/// clears the UI entry as needed. Idempotent.
fn teardown(state: &mut State, time: &CanopusTimeObj) {
    let ctx = state.context;
    for timer in [
        core::mem::replace(&mut state.timer, -1),
        core::mem::replace(&mut state.expiry_timer, -1),
    ] {
        if timer >= 0 && !ctx.is_null() {
            unsafe { (time.timer_destroy)(ctx, timer) };
        }
    }
    state.context = null();
    state.ui_ctx = null_mut();
    state.visible = false;
    state.page = Page::Home;
    state.last_signature = None;
    state.receiver.reset_session();
    state.icon_upload = None;
}

extern "C" fn query(writer: *mut StatusWriterV1) -> i32 {
    let Some(writer) = (unsafe { writer.as_mut() }) else {
        return -1;
    };
    if !unsafe { canopus_runtime::status_put_u32(writer, u32::from_le_bytes(*b"BATH")) } {
        return -1;
    }
    canopus_runtime::status_writer_publish(writer);
    0
}

#[no_mangle]
pub extern "C" fn canopus_mod_stop(ctx: *const ContextV1) -> i32 {
    let was_active = with_state(|state| {
        if state.context.is_null() {
            return false;
        }
        if let Some(time) = time(state.context) {
            teardown(state, time);
        } else {
            state.context = null();
            state.visible = false;
            state.ui_ctx = null_mut();
        }
        true
    })
    .unwrap_or(false);
    if was_active {
        if unsafe { services_has(ctx, SVC_CONNECT, 1) } {
            let _ = connect::unlisten(ctx.cast());
        }
        let context = ctx.cast::<CanopusContext>();
        if let Some(context_ref) = unsafe { context.as_ref() } {
            if !context_ref.ui.is_null() {
                let _ = unsafe { ((*context_ref.ui).set_entry)(ctx, null()) };
            }
        }
    }
    0
}

unsafe extern "C" fn receive(
    ctx: *const ContextV1,
    kind: u32,
    data: *const c_void,
    len: u32,
    _user: *mut c_void,
) {
    if kind != CONNECT_BINARY || data.is_null() || len == 0 || len > CONNECT_DATA_MAX {
        return;
    }
    let Some(time) = time(ctx) else { return };
    let input = unsafe { core::slice::from_raw_parts(data.cast::<u8>(), len as usize) };
    let ack = with_state(|state| {
        if state.context != ctx {
            return None;
        }
        if let Some(request) = bandtotp_core::icons::read_request(input) {
            // Icon sync is protocol-visible (the plugin补传s brand icons),
            // so receiving/storing/pruning stays exactly as upstream; the
            // icons are displayed in the home list and on the detail page.
            let (reply, published) = icons::receive(
                ctx.cast(),
                &state.receiver,
                &mut state.icon_upload,
                request,
            );
            if published {
                state.refresh_icon_presence();
                state.render(false);
            }
            return Some(reply);
        }
        let monotonic = state.clock.observe(unsafe { (time.monotonic_ms)(ctx) });
        let revision = state.receiver.revision();
        let previous_activity = state.receiver.transaction_activity_ms();
        let previous_icons = if matches!(input.get(3), Some(3 | 12)) {
            state
                .receiver
                .vault()
                .iter()
                .map(|entry| bandtotp_core::icons::path(entry.issuer.as_str()))
                .collect::<heapless::Vec<_, { bandtotp_core::MAX_ENTRIES }>>()
        } else {
            heapless::Vec::new()
        };
        let reply = state.receiver.receive(input, monotonic, |vault| {
            storage::save(ctx.cast(), vault).is_ok()
        });
        let activity = state.receiver.transaction_activity_ms();
        if activity != previous_activity {
            if activity.is_some() {
                if unsafe { services_has(ctx, SVC_TIME, 2) } {
                    let _ = unsafe { (time.timer_set_background)(ctx, state.expiry_timer, 1) };
                }
                let _ = unsafe { (time.timer_start)(ctx, state.expiry_timer) };
            } else {
                let _ = unsafe { (time.timer_stop)(ctx, state.expiry_timer) };
            }
            state.render(false);
        }
        if state.receiver.revision() != revision {
            state.icon_upload = None;
            icons::prune(ctx.cast(), &previous_icons, state.receiver.vault());
            state.storage_error = false;
            state.notice = Notice::None;
            state.refresh_icon_presence();
            state.render(false);
        }
        reply
    })
    .flatten();
    if let Some(ack) = ack {
        let _ = connect::send_binary(ctx.cast(), &ack);
    }
}

unsafe extern "C" fn expire_sync(ctx: *const ContextV1, timer: i32, _user: *mut c_void) {
    let Some(time) = time(ctx) else { return };
    let _ = with_state(|state| {
        if state.context == ctx && state.expiry_timer == timer {
            let monotonic = state.clock.observe(unsafe { (time.monotonic_ms)(ctx) });
            state.receiver.expire(monotonic);
            state.render(false);
        }
    });
}

unsafe extern "C" fn tick(ctx: *const ContextV1, timer: i32, _user: *mut c_void) {
    let _ = with_state(|state| {
        if state.context == ctx && state.timer == timer && state.visible {
            state.flush_pill_setting();
            // Super-island toast on the 30 s refresh boundary, only
            // while the app is open (the tick timer stops on
            // pause/close). First tick after opening only sets the
            // baseline. Missing o65m_core degrades silently in pill.
            if state.pill_enabled && !state.receiver.vault().is_empty() {
                if let Some(time) = time(state.context) {
                    if let Some(ms) = state.unix_ms(time) {
                        let period = ms / (u64::from(HOME_PERIOD_SECS) * 1_000);
                        if let Some(last) = state.last_period.replace(period) {
                            if period != last {
                                pill::show_pill(
                                    state.context.cast(),
                                    c"验证码已刷新",
                                    1_500,
                                );
                            }
                        }
                    }
                }
            }
            state.render(false);
        }
    });
}

static UI_ENTRY: UiEntryV1 = UiEntryV1 {
    struct_size: size_of::<UiEntryV1>() as u32,
    // 8 bytes, within the 23-byte label limit.
    label: APP_NAME.as_ptr(),
    on_open: Some(on_open),
    on_event: Some(on_event),
    on_back: Some(on_back),
    on_close: Some(on_close),
    user_data: null_mut(),
    page_count: 0,
    on_resume: Some(on_resume),
    on_pause: Some(on_pause),
};

fn open_page(state: &mut State, ui: *mut c_void) -> i32 {
    state.ui_ctx = ui;
    state.visible = true;
    state.last_period = None;
    state.last_signature = None;
    state.refresh_icon_presence();
    if let Some(time) = time(state.context) {
        if state.timer >= 0 {
            let _ = unsafe { (time.timer_start)(state.context, state.timer) };
        }
    }
    state.render(true)
}

unsafe extern "C" fn on_open(
    ctx: *const ContextV1,
    ui: *mut c_void,
    _user_data: *mut c_void,
) -> i32 {
    with_state(|state| {
        if state.context != ctx {
            return -16;
        }
        state.page = Page::Home;
        state.notice = Notice::None;
        open_page(state, ui)
    })
    .unwrap_or(-16)
}

unsafe extern "C" fn on_resume(
    ctx: *const ContextV1,
    ui: *mut c_void,
    _route: u32,
    _user_data: *mut c_void,
) -> i32 {
    with_state(|state| {
        if state.context != ctx {
            return -16;
        }
        open_page(state, ui)
    })
    .unwrap_or(-16)
}

unsafe extern "C" fn on_pause(ctx: *const ContextV1, _route: u32, _user_data: *mut c_void) {
    with_state(|state| {
        if state.context != ctx {
            return;
        }
        state.flush_pill_setting();
        state.visible = false;
        state.last_period = None;
        state.ui_ctx = null_mut();
        state.last_signature = None;
        if let Some(time) = time(state.context) {
            if state.timer >= 0 {
                let _ = unsafe { (time.timer_stop)(state.context, state.timer) };
            }
        }
    });
}

unsafe extern "C" fn on_close(ctx: *const ContextV1, _user_data: *mut c_void) {
    with_state(|state| {
        if state.context != ctx {
            return;
        }
        state.flush_pill_setting();
        state.visible = false;
        state.last_period = None;
        state.ui_ctx = null_mut();
        state.page = Page::Home;
        state.last_signature = None;
        if let Some(time) = time(state.context) {
            if state.timer >= 0 {
                let _ = unsafe { (time.timer_stop)(state.context, state.timer) };
            }
        }
    });
}

unsafe extern "C" fn on_event(
    ctx: *const ContextV1,
    ui: *mut c_void,
    event: *const UiEventV1,
    _user_data: *mut c_void,
) -> i32 {
    let Some(event) = (unsafe { event.as_ref() }) else {
        return UI_OK;
    };
    if event.type_ != UI_EVENT_ACTIVATE && event.type_ != UI_EVENT_VALUE_CHANGED {
        return UI_OK;
    }
    let event_id = event.event_id;
    with_state(|state| {
        if state.context != ctx {
            return UI_OK;
        }
        state.ui_ctx = ui;
        state.visible = true;
        match event_id {
            EV_ABOUT => state.page = Page::About,
            EV_SETTINGS => state.page = Page::Settings,
            EV_PILL_TOGGLE => {
                // Flip + redraw only. No icon re-read and no file
                // write here: both ran synchronously inside the
                // switch's VALUE_CHANGED dispatch in v1.3.2 and
                // stalled its slide animation. Persistence is
                // deferred to the tick / pause / close flush.
                state.pill_enabled = !state.pill_enabled;
                state.pill_dirty = true;
            }
            EV_DELETE => {
                if let Page::Detail(index) = state.page {
                    state.page = Page::DeleteConfirm(index);
                }
            }
            EV_CANCEL_DELETE => {
                if let Page::DeleteConfirm(index) = state.page {
                    state.page = Page::Detail(index);
                }
            }
            EV_CONFIRM_DELETE => {
                if let Page::DeleteConfirm(index) = state.page {
                    delete_entry(state, index);
                }
            }
            EV_PREV_PAGE => state.home_page = state.home_page.saturating_sub(1),
            EV_NEXT_PAGE => state.home_page += 1,
            id if id >= EV_ENTRY_BASE => {
                let index = (id - EV_ENTRY_BASE) as usize;
                if index < state.receiver.vault().len() {
                    state.page = Page::Detail(index);
                    state.notice = Notice::None;
                    state.refresh_icon_presence();
                }
            }
            _ => return UI_OK,
        }
        if event_id != EV_PILL_TOGGLE {
            state.refresh_icon_presence();
        }
        state.render(true)
    })
    .unwrap_or(UI_OK)
}

fn delete_entry(state: &mut State, index: usize) {
    let Some(entry) = state.receiver.vault().get(index).cloned() else {
        state.page = Page::Home;
        return;
    };
    let previous_icon = bandtotp_core::icons::path(entry.issuer.as_str());
    let context = state.context.cast::<CanopusContext>();
    if state
        .receiver
        .remove_entry(index, |vault| storage::save(context, vault).is_ok())
    {
        state.icon_upload = None;
        icons::prune(context, &[previous_icon], state.receiver.vault());
        state.storage_error = false;
        state.notice = Notice::None;
        state.page = Page::Home;
    } else {
        state.notice = Notice::DeleteFailed;
        state.page = Page::Detail(index);
    }
}

/// Sub-pages consume back and redraw the parent; the home page returns 1
/// so the Manager closes the page.
unsafe extern "C" fn on_back(
    ctx: *const ContextV1,
    ui: *mut c_void,
    _user_data: *mut c_void,
) -> i32 {
    with_state(|state| {
        if state.context != ctx {
            return 1;
        }
        state.ui_ctx = ui;
        state.visible = true;
        match state.page {
            Page::Home => 1,
            Page::Detail(_) | Page::About | Page::Settings => {
                state.page = Page::Home;
                state.notice = Notice::None;
                state.refresh_icon_presence();
                state.render(true);
                0
            }
            Page::DeleteConfirm(index) => {
                state.page = Page::Detail(index);
                state.refresh_icon_presence();
                state.render(true);
                0
            }
        }
    })
    .unwrap_or(1)
}

const fn pack<const N: usize>(source: &[u8]) -> [u8; N] {
    let mut output = [0; N];
    let mut index = 0;
    while index < source.len() && index < N {
        output[index] = source[index];
        index += 1;
    }
    output
}

#[no_mangle]
pub static canopus_module_descriptor: ModuleDescriptorV1 = ModuleDescriptorV1 {
    struct_size: size_of::<ModuleDescriptorV1>() as u32,
    abi_major: ABI_MAJOR,
    abi_minor: ABI_MINOR,
    // Managed UI + launcher registration in activate(), like sleep-h4-o65m;
    // no native firmware page is published.
    flags: 0,
    module_id: pack(b"bandauth"),
    module_version: pack(env!("CARGO_PKG_VERSION").as_bytes()),
    build_id: pack(concat!("bandauth-", env!("CARGO_PKG_VERSION")).as_bytes()),
    target_id: pack(env!("CANOPUS_TARGET_ID").as_bytes()),
    prepare: Some(prepare),
    activate: Some(activate),
    deactivate: Some(canopus_mod_stop),
    stop: Some(canopus_mod_stop),
    query: Some(query),
    publish_native_app: None,
    publish_native_app_stage: None,
};
