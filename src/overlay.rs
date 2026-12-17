//! The modal modern preset panel drawn above the game. While open, private low-level mouse and
//! keyboard guards plus the Luau companion suspend player controls so mouse movement/left click
//! can never rotate the camera or trigger gameplay. The OPEN flag is cleared first when the panel
//! closes, so hook callbacks pass input through immediately while the hooks themselves are
//! uninstalled and the game-side control lock is released.

use std::collections::VecDeque;
use std::sync::atomic::{
    AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering::Relaxed,
};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, DeleteDC, DeleteObject, DrawTextW, EndPaint, GdiGradientFill,
    GetStockObject, InvalidateRect, RoundRect, ScreenToClient, SelectObject, SetBkMode,
    SetDCBrushColor, SetDCPenColor, SetTextColor, SetWindowRgn, UpdateWindow, CLEARTYPE_QUALITY,
    DC_BRUSH, DC_PEN, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, GRADIENT_FILL_RECT_V,
    GRADIENT_RECT, HBITMAP, HDC, HFONT, HGDIOBJ, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
    TRIVERTEX,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, VK_ESCAPE, VK_OEM_PLUS};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowThreadProcessId, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
    RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, CS_DBLCLKS,
    CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, LWA_ALPHA, MSG,
    MSLLHOOKSTRUCT, SM_CXDOUBLECLK, SM_CXSCREEN, SM_CYDOUBLECLK, SM_CYSCREEN, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SYSKEYUP, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::{photos, roster, settings};

const WIDTH: i32 = 960;
const HEIGHT: i32 = 550;
const HINT_WIDTH: i32 = 620;
const HINT_HEIGHT: i32 = 54;
const SLOT_X: i32 = 40;
const SLOT_Y: i32 = 140;
const SLOT_W: i32 = 280;
const SLOT_H: i32 = 52;
const SLOT_GAP_X: i32 = 20;
const SLOT_GAP_Y: i32 = 8;
const SLOT_COLS: usize = 3;
const PAGE_SLOTS: usize = 12;
pub(crate) const PANEL_SLOTS: usize = settings::NATIVE_PRESET_SLOTS + roster::GUEST_OUTFITS.len();
const PAGES: usize = PANEL_SLOTS.div_ceil(PAGE_SLOTS);
const LOADED_GUEST_WORDS: usize = (roster::GUEST_OUTFITS.len() + 63) / 64;
const PAGE_NAV_Y: i32 = 410;
const PAGE_NAV_H: i32 = 28;
const ACTION_ROW_Y: i32 = 450;
const ACTION_H: i32 = 46;
const PROTAGONIST_CARD_X: i32 = 40;
const PROTAGONIST_CARD_Y: i32 = 124;
const PROTAGONIST_CARD_W: i32 = 170;
const PROTAGONIST_CARD_H: i32 = 92;
const PROTAGONIST_CARD_GAP_X: i32 = 12;
const PROTAGONIST_CARD_GAP_Y: i32 = 12;
const PROTAGONIST_CARD_COLS: i32 = 5;
const PROTAGONIST_CARDS_PER_PAGE: usize = 10;
const PROTAGONIST_PAGES: usize =
    (PROTAGONIST_CARDS.len() + PROTAGONIST_CARDS_PER_PAGE - 1) / PROTAGONIST_CARDS_PER_PAGE;
const TAB_Y: i32 = 56;
const TAB_W: i32 = 280;
const TAB_H: i32 = 36;
const PANEL_TIMER_ID: usize = 0x4d;
const PANEL_POLL_MS: u32 = 25;
const TOAST_WIDTH: i32 = 520;
const TOAST_HEIGHT: i32 = 72;
const TOAST_TIMER_ID: usize = 0x4e;
const TOAST_LIFETIME: Duration = Duration::from_secs(3);
const PANEL_OPEN_ALPHA: u8 = 255;
const SELECTION_PULSE: Duration = Duration::from_millis(260);
const TOAST_ENTER: Duration = Duration::from_millis(220);
const TOAST_EXIT: Duration = Duration::from_millis(300);
const SLIDE_DISTANCE: i32 = 12;
const HOVER_PREFETCH_DELAY: Duration = Duration::from_millis(120);
const SLOT_MOTION_BASE: isize = 1000;
const CARD_MOTION_BASE: isize = 3000;
const NO_HOVER: isize = -1;
const NO_BORDER: u32 = u32::MAX;
const WM_APP_SYNC_INPUT_HOOK: u32 = 0x8000 + 0x4f;
const WM_APP_PANEL_MOUSE: u32 = 0x8000 + 0x50;

const BG_TOP: u32 = rgb(24, 20, 32);
const BG_BOTTOM: u32 = rgb(10, 9, 15);
const HEADER_TOP: u32 = rgb(35, 29, 46);
const HEADER_BOTTOM: u32 = rgb(20, 17, 28);
const SURFACE: u32 = rgb(29, 25, 39);
const SURFACE_HOVER: u32 = rgb(47, 40, 59);
const SURFACE_SELECTED: u32 = rgb(64, 50, 49);
const SURFACE_ACTIVE: u32 = rgb(45, 55, 48);
const SURFACE_BUTTON: u32 = rgb(39, 34, 51);
const SURFACE_BUTTON_HOVER: u32 = rgb(62, 51, 65);
const SURFACE_PRIMARY: u32 = rgb(126, 89, 55);
const SURFACE_PRIMARY_HOVER: u32 = rgb(157, 112, 68);
const SURFACE_DANGER: u32 = rgb(69, 42, 52);
const SURFACE_DANGER_HOVER: u32 = rgb(96, 55, 67);
const BORDER: u32 = rgb(66, 56, 78);
const BORDER_HOVER: u32 = rgb(139, 111, 121);
const GOLD: u32 = rgb(217, 181, 126);
const GOLD_BRIGHT: u32 = rgb(248, 225, 181);
const GOLD_DIM: u32 = rgb(151, 120, 84);
const ROSE: u32 = rgb(194, 124, 144);
const TEXT: u32 = rgb(249, 245, 238);
const TEXT_MUTED: u32 = rgb(185, 177, 195);
const TEXT_DIM: u32 = rgb(139, 130, 153);
const SUCCESS: u32 = rgb(155, 205, 177);
const SUCCESS_BG: u32 = rgb(32, 54, 45);
const WARNING: u32 = rgb(235, 188, 129);
const WARNING_BG: u32 = rgb(66, 50, 34);
const INK_PRESSED: u32 = rgb(12, 10, 17);
static OPEN: AtomicBool = AtomicBool::new(false);
static HWND_VALUE: AtomicIsize = AtomicIsize::new(0);
static MOUSE_HOOK: AtomicIsize = AtomicIsize::new(0);
static KEYBOARD_HOOK: AtomicIsize = AtomicIsize::new(0);
static HOOK_OWNER_THREAD: AtomicU32 = AtomicU32::new(0);
static HOOK_SYNC_DONE: AtomicBool = AtomicBool::new(false);
static PANEL_MOUSE_DOWN_INSIDE: AtomicBool = AtomicBool::new(false);
static TOAST_HWND: AtomicIsize = AtomicIsize::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
static STATUS: Mutex<String> = Mutex::new(String::new());
static TOAST_TEXT: Mutex<String> = Mutex::new(String::new());
static TOAST_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
static TOAST_STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static SELECTION_AT: Mutex<Option<Instant>> = Mutex::new(None);
static SELECTED_SLOT: AtomicIsize = AtomicIsize::new(0);
static PAGE: AtomicIsize = AtomicIsize::new(0);
static LAST_APPLIED_GUEST: AtomicIsize = AtomicIsize::new(-1);
static LOADED_GUEST: [AtomicU64; LOADED_GUEST_WORDS] =
    [const { AtomicU64::new(0) }; LOADED_GUEST_WORDS];
static ACTION: AtomicIsize = AtomicIsize::new(0);
static PREVIOUS_FOREGROUND: AtomicIsize = AtomicIsize::new(0);
static PANEL_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static DOUBLE_CLICK_SUPPRESS_UP: AtomicBool = AtomicBool::new(false);
static POINTER_X: AtomicIsize = AtomicIsize::new(0);
static POINTER_Y: AtomicIsize = AtomicIsize::new(0);
static POINTER_INSIDE: AtomicBool = AtomicBool::new(false);
static MOUSE_DOWN: AtomicBool = AtomicBool::new(false);
static HOVER_TARGET: AtomicIsize = AtomicIsize::new(NO_HOVER);
static HOVER_LEVEL: AtomicU8 = AtomicU8::new(0);
static PRESS_LEVEL: AtomicU8 = AtomicU8::new(0);
static HOVER_SINCE: Mutex<Option<(isize, Instant)>> = Mutex::new(None);
static PANEL_TAB: AtomicU8 = AtomicU8::new(PanelTab::Wardrobe as u8);
static PROTAGONIST_PAGE: AtomicU8 = AtomicU8::new(0);
/// Model cards are selectable like wardrobe cards. A selection only moves this highlight; only
/// a double-click (or an explicit action button) publishes `ACTION` and closes the panel.
static SELECTED_PROTAGONIST: AtomicU8 = AtomicU8::new(u8::MAX);
static PANEL_MOUSE_EVENTS: Mutex<VecDeque<PanelMouseEvent>> = Mutex::new(VecDeque::new());
static PANEL_DOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_PANEL_CLICK: Mutex<Option<PanelClick>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct PanelMouseEvent {
    is_down: bool,
    x: i32,
    y: i32,
    at: Instant,
}

#[derive(Clone, Copy)]
struct PanelClick {
    down_at: Instant,
    x: i32,
    y: i32,
    target: isize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PanelTab {
    Wardrobe = 0,
    Protagonist = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelAction {
    Apply,
    SetDefault,
    Naked,
    Restore,
    Close,
    RestoreFitnessBody,
    SelectMandy,
    SelectLucia,
    SelectVicki,
    SelectBailey,
    SelectPhoto(usize),
    SearchPhoto(usize),
    ConfirmPhoto(usize),
    DeletePhoto(usize),
    ConfirmPreview,
    CancelPreview,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(dead_code)] // Kept for decoding older catalogue tests; the visible panel always uses Whole.
pub enum ClothingPart {
    Whole,
    Top,
    Bottom,
    Feet,
    Socks,
    Full,
}

impl ClothingPart {
    pub fn label(self) -> &'static str {
        match self {
            Self::Whole => "整套",
            Self::Top => "上衣",
            Self::Bottom => "下装",
            Self::Feet => "鞋子",
            Self::Socks => "袜子",
            Self::Full => "连体",
        }
    }
}

impl PanelAction {
    fn code(self) -> isize {
        match self {
            Self::Apply => 1,
            Self::SetDefault => 82,
            Self::Naked => 2,
            Self::Restore => 3,
            Self::Close => 4,
            Self::RestoreFitnessBody => 5,
            Self::SelectMandy => 6,
            Self::SelectLucia => 7,
            Self::SelectVicki => 8,
            Self::SelectBailey => 9,
            Self::SelectPhoto(i) => 10 + i as isize,
            Self::SearchPhoto(i) => 30 + i as isize,
            Self::ConfirmPhoto(i) => 50 + i as isize,
            Self::DeletePhoto(i) => 60 + i as isize,
            Self::ConfirmPreview => 80,
            Self::CancelPreview => 81,
        }
    }

    fn from_code(code: isize) -> Option<Self> {
        match code {
            1 => Some(Self::Apply),
            82 => Some(Self::SetDefault),
            2 => Some(Self::Naked),
            3 => Some(Self::Restore),
            4 => Some(Self::Close),
            5 => Some(Self::RestoreFitnessBody),
            6 => Some(Self::SelectMandy),
            7 => Some(Self::SelectLucia),
            8 => Some(Self::SelectVicki),
            9 => Some(Self::SelectBailey),
            10..=15 => Some(Self::SelectPhoto((code - 10) as usize)),
            30..=35 => Some(Self::SearchPhoto((code - 30) as usize)),
            50..=55 => Some(Self::ConfirmPhoto((code - 50) as usize)),
            60..=65 => Some(Self::DeletePhoto((code - 60) as usize)),
            80 => Some(Self::ConfirmPreview),
            81 => Some(Self::CancelPreview),
            _ => None,
        }
    }

    pub fn character_id(self) -> Option<&'static str> {
        match self {
            Self::SelectMandy => Some("mandy"),
            Self::SelectLucia => Some("lucia"),
            Self::SelectVicki => Some("vicki"),
            Self::SelectBailey => Some("bailey"),
            Self::SelectPhoto(i) => photos::SLOTS.get(i).map(|s| s.0),
            _ => None,
        }
    }

    pub fn character_name(self) -> Option<&'static str> {
        match self {
            Self::SelectMandy => Some("Mandy"),
            Self::SelectLucia => Some("原版露西亚"),
            Self::SelectVicki => Some("Vicki"),
            Self::SelectBailey => Some("Bailey Moore"),
            Self::SelectPhoto(i) => photos::SLOTS.get(i).map(|s| s.1),
            _ => None,
        }
    }
}

const fn photo_card(i: usize) -> (PanelAction, &'static str, &'static str, &'static str) {
    let (id, title, detail) = photos::SLOTS[i];
    (PanelAction::SelectPhoto(i), id, title, detail)
}

const PROTAGONIST_CARDS: &[(PanelAction, &str, &str, &str)] = &[
    (PanelAction::SelectMandy, "mandy", "Mandy", "美化主角"),
    (PanelAction::SelectLucia, "lucia", "原版露西亚", "恢复原生"),
    (PanelAction::SelectVicki, "vicki", "Vicki", "特殊角色"),
    (
        PanelAction::SelectBailey,
        "bailey",
        "Bailey",
        "Moore · 特殊角色",
    ),
    photo_card(0),
    photo_card(1),
    photo_card(2),
    photo_card(3),
    photo_card(4),
    photo_card(5),
];

fn panel_tab() -> PanelTab {
    match PANEL_TAB.load(Relaxed) {
        2 => PanelTab::Protagonist,
        _ => PanelTab::Wardrobe,
    }
}

fn set_panel_tab(tab: PanelTab) {
    PANEL_TAB.store(tab as u8, Relaxed);
    bump_selection();
    if tab == PanelTab::Protagonist {
        focus_panel_context();
    }
}

/// Focus the card being confirmed when a preview is active; otherwise focus the model already
/// stored in the INI. This removes any need to hunt for or reconfirm a saved choice.
fn focus_panel_context() {
    let target = settings::custom_model()
        .and_then(|slot| photos::SLOTS.get(slot).map(|row| row.0))
        .unwrap_or_else(|| settings::character(0).id);
    if let Some(index) = photos::slot(target) {
        photos::focus(index);
    }
    if let Some(position) = PROTAGONIST_CARDS
        .iter()
        .position(|&(_, id, _, _)| id == target)
    {
        PROTAGONIST_PAGE.store((position / PROTAGONIST_CARDS_PER_PAGE) as u8, Relaxed);
        SELECTED_PROTAGONIST.store(PROTAGONIST_CARDS[position].0.code() as u8, Relaxed);
    }
}

pub(crate) fn selected_protagonist_action() -> Option<PanelAction> {
    let code = SELECTED_PROTAGONIST.load(Relaxed);
    (code != u8::MAX)
        .then(|| PanelAction::from_code(code as isize))
        .flatten()
}

pub(crate) fn is_protagonist_tab() -> bool {
    panel_tab() == PanelTab::Protagonist
}

pub(crate) fn visible_slot_bounds() -> (usize, usize) {
    let first = page() * PAGE_SLOTS;
    (first, (first + PAGE_SLOTS).min(PANEL_SLOTS))
}

fn protagonist_page() -> usize {
    (PROTAGONIST_PAGE.load(Relaxed) as usize).min(PROTAGONIST_PAGES - 1)
}

fn protagonist_cards_on_page(
    page: usize,
) -> &'static [(PanelAction, &'static str, &'static str, &'static str)] {
    let start = page.min(PROTAGONIST_PAGES - 1) * PROTAGONIST_CARDS_PER_PAGE;
    let end = (start + PROTAGONIST_CARDS_PER_PAGE).min(PROTAGONIST_CARDS.len());
    &PROTAGONIST_CARDS[start..end]
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

fn mix_color(from: u32, to: u32, amount: u8) -> u32 {
    let t = u32::from(amount);
    let inv = 255 - t;
    let channel = |shift: u32| {
        let a = (from >> shift) & 0xff;
        let b = (to >> shift) & 0xff;
        ((a * inv + b * t) / 255) as u8
    };
    rgb(channel(0), channel(8), channel(16))
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn shorten(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        value.to_string()
    } else {
        format!(
            "{}…",
            value
                .chars()
                .take(max_chars.saturating_sub(1))
                .collect::<String>()
        )
    }
}

fn bump_selection() {
    *SELECTION_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

fn selection_pulse() -> u8 {
    let started = *SELECTION_AT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(started) = started else {
        return 0;
    };
    let elapsed = started.elapsed();
    if elapsed >= SELECTION_PULSE {
        return 0;
    }
    let t = 1.0 - elapsed.as_secs_f32() / SELECTION_PULSE.as_secs_f32();
    (t.clamp(0.0, 1.0) * 255.0) as u8
}

fn interaction_levels(target: isize) -> (u8, u8) {
    if target == NO_HOVER || HOVER_TARGET.load(Relaxed) != target {
        return (0, 0);
    }
    (
        HOVER_LEVEL.load(Relaxed),
        if MOUSE_DOWN.load(Relaxed) {
            PRESS_LEVEL.load(Relaxed)
        } else {
            0
        },
    )
}

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

pub fn selected_slot() -> usize {
    (SELECTED_SLOT.load(Relaxed).max(0) as usize).min(PANEL_SLOTS - 1)
}

pub fn selected_part() -> ClothingPart {
    // The panel exposes complete outfits only. The component modes remain in the internal
    // compatibility code so old preferences and saved catalogue data still decode safely.
    ClothingPart::Whole
}

pub fn is_guest_slot(index: usize) -> bool {
    index >= settings::NATIVE_PRESET_SLOTS && index < PANEL_SLOTS
}

pub fn guest_outfit(index: usize) -> Option<&'static roster::GuestOutfit> {
    index
        .checked_sub(settings::NATIVE_PRESET_SLOTS)
        .and_then(roster::guest)
}

/// Remember the last guest look applied in this game session. Reopening the panel jumps to its
/// page and slot instead of starting from the slow native/wardrobe part of the list.
pub fn remember_guest_slot(index: usize) {
    if is_guest_slot(index) {
        LAST_APPLIED_GUEST.store(index as isize, Relaxed);
    }
}

/// Return to the normal wardrobe position after applying a Mandy-native or user wardrobe look.
pub fn forget_guest_slot() {
    LAST_APPLIED_GUEST.store(-1, Relaxed);
}

fn preferred_open_slot(remembered: isize, wardrobe: usize) -> usize {
    let remembered = usize::try_from(remembered).ok();
    remembered
        .filter(|&slot| is_guest_slot(slot))
        .unwrap_or(wardrobe)
        .min(PANEL_SLOTS - 1)
}

pub fn entry_label(index: usize) -> String {
    if settings::is_native_slot(index) {
        settings::slot_label(index)
    } else {
        guest_outfit(index).map_or_else(
            || "无效服装".to_string(),
            |outfit| format!("{} · {}", outfit.category, outfit.label),
        )
    }
}

pub fn entry_filled(index: usize) -> bool {
    is_guest_slot(index) || settings::user_preset_filled(index)
}

/// Record that a guest preset was actually applied successfully during this game session.
/// Returns `true` only for the first successful application, so the caller can show the
/// three-second "outfit acquired" hint exactly once per outfit per session.
pub fn mark_guest_loaded(index: usize) -> bool {
    let Some(guest) = index.checked_sub(settings::NATIVE_PRESET_SLOTS) else {
        return false;
    };
    if guest >= roster::GUEST_OUTFITS.len() {
        return false;
    }
    let bit = 1u64 << (guest % 64);
    LOADED_GUEST[guest / 64].fetch_or(bit, Relaxed) & bit == 0
}

fn guest_session_loaded(index: usize) -> bool {
    let Some(guest) = index.checked_sub(settings::NATIVE_PRESET_SLOTS) else {
        return false;
    };
    guest < roster::GUEST_OUTFITS.len()
        && LOADED_GUEST[guest / 64].load(Relaxed) & (1u64 << (guest % 64)) != 0
}

/// Native Mandy looks are part of the game. A guest preset is available when its source model
/// is resident now, or when this exact preset completed loading earlier in this session.
fn slot_resources_loaded(index: usize) -> bool {
    settings::is_native_slot(index)
        || guest_session_loaded(index)
        || guest_outfit(index)
            .is_some_and(|outfit| crate::wears::source_resident(outfit.source_key))
}

fn page() -> usize {
    (PAGE.load(Relaxed).max(0) as usize).min(PAGES - 1)
}

fn show_page(page: usize) {
    PAGE.store(page.min(PAGES - 1) as isize, Relaxed);
}

pub fn take_action() -> Option<(PanelAction, usize)> {
    let action = PanelAction::from_code(ACTION.swap(0, Relaxed))?;
    Some((action, selected_slot()))
}

pub fn set_status(text: impl Into<String>) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
    redraw();
}

fn panel_origin() -> (i32, i32) {
    unsafe {
        (
            (GetSystemMetrics(SM_CXSCREEN) - WIDTH).max(0) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - HEIGHT).max(0) / 2,
        )
    }
}

fn toast_origin() -> (i32, i32) {
    unsafe {
        (
            (GetSystemMetrics(SM_CXSCREEN) - TOAST_WIDTH - 24).max(0),
            (GetSystemMetrics(SM_CYSCREEN) - TOAST_HEIGHT - 120).max(0),
        )
    }
}

unsafe fn set_rounded_region(hwnd: HWND, width: i32, height: i32, radius: i32) {
    let region = unsafe { CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius) };
    if !region.is_null() {
        unsafe {
            SetWindowRgn(hwnd, region, 1);
        }
    }
}

/// Non-modal three-second notification used when a dynamically streamed outfit becomes usable.
/// It never takes focus or mouse input and therefore cannot interrupt gameplay or the modal panel.
pub fn show_toast(text: impl Into<String>) {
    let now = Instant::now();
    *TOAST_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
    *TOAST_UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = Some(now + TOAST_LIFETIME);
    *TOAST_STARTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
    let hwnd = TOAST_HWND.load(Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    let (x, y) = toast_origin();
    unsafe {
        set_rounded_region(hwnd, TOAST_WIDTH, TOAST_HEIGHT, 18);
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y + SLIDE_DISTANCE,
            TOAST_WIDTH,
            TOAST_HEIGHT,
            SWP_NOACTIVATE,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        InvalidateRect(hwnd, std::ptr::null(), 0);
        UpdateWindow(hwnd);
    }
}

fn expire_toast() {
    let now = Instant::now();
    let (until, started, expired) = {
        let mut until = TOAST_UNTIL.lock().unwrap_or_else(|e| e.into_inner());
        let Some(deadline) = *until else {
            return;
        };
        let mut started = TOAST_STARTED.lock().unwrap_or_else(|e| e.into_inner());
        if now >= deadline {
            *until = None;
            *started = None;
            (deadline, None, true)
        } else {
            (deadline, started.or(Some(now)), false)
        }
    };
    let hwnd = TOAST_HWND.load(Relaxed) as HWND;
    if expired {
        if !hwnd.is_null() {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        return;
    }
    if hwnd.is_null() {
        return;
    }
    let started = started.unwrap_or(now);
    let enter =
        ease_out_cubic(now.duration_since(started).as_secs_f32() / TOAST_ENTER.as_secs_f32());
    let remaining = until.duration_since(now);
    let exit = if remaining < TOAST_EXIT {
        (remaining.as_secs_f32() / TOAST_EXIT.as_secs_f32()).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let visible = enter.min(exit);
    let alpha = (12.0 + visible * 236.0).clamp(0.0, 248.0) as u8;
    let (x, y) = toast_origin();
    unsafe {
        SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y + ((1.0 - enter) * SLIDE_DISTANCE as f32) as i32,
            TOAST_WIDTH,
            TOAST_HEIGHT,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

pub fn set_open(open: bool) {
    let was_open = OPEN.swap(open, Relaxed);
    if was_open == open {
        return;
    }
    HOOK_SYNC_DONE.store(false, Relaxed);
    DOUBLE_CLICK_SUPPRESS_UP.store(false, Relaxed);
    MOUSE_DOWN.store(false, Relaxed);
    PANEL_MOUSE_DOWN_INSIDE.store(false, Relaxed);
    POINTER_INSIDE.store(false, Relaxed);
    HOVER_TARGET.store(NO_HOVER, Relaxed);
    HOVER_LEVEL.store(0, Relaxed);
    PRESS_LEVEL.store(0, Relaxed);
    *HOVER_SINCE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *PANEL_DOWN_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAST_PANEL_CLICK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    PANEL_MOUSE_EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    if !open {
        crate::wears::set_panel_input_blocked(false);
        request_input_hook_sync();
    }
    if open {
        photos::reset();
        focus_panel_context();
        *SELECTION_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let selected =
            preferred_open_slot(LAST_APPLIED_GUEST.load(Relaxed), settings::wardrobe_slot());
        SELECTED_SLOT.store(selected as isize, Relaxed);
        show_page(selected / PAGE_SLOTS);
        let foreground = unsafe { GetForegroundWindow() };
        PREVIOUS_FOREGROUND.store(foreground as isize, Relaxed);
        *STATUS.lock().unwrap_or_else(|e| e.into_inner()) =
            "顶部切换分区 · 单击选中 · 双击穿戴".to_string();
        crate::log("preset panel: opened with =");
        crate::wears::set_panel_input_blocked(true);
    }
    let hwnd = HWND_VALUE.load(Relaxed) as HWND;
    if hwnd.is_null() {
        if open {
            OPEN.store(false, Relaxed);
            crate::wears::set_panel_input_blocked(false);
        }
        request_input_hook_sync();
        return;
    }
    unsafe {
        if open {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                style & !(WS_EX_NOACTIVATE as isize | WS_EX_TRANSPARENT as isize),
            );
            set_rounded_region(hwnd, WIDTH, HEIGHT, 24);
            let (x, y) = panel_origin();
            SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                WIDTH,
                HEIGHT,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOREDRAW,
            );
            // Show the re-used window with zero alpha, synchronously paint the complete panel,
            // then reveal it at full opacity in one step. This avoids both stale hint pixels and
            // the old 40 Hz fade/slide that looked like a flash on high-refresh displays.
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            refresh_pointer_from_system(hwnd);
            HOVER_LEVEL.store(
                if HOVER_TARGET.load(Relaxed) == NO_HOVER {
                    0
                } else {
                    u8::MAX
                },
                Relaxed,
            );
            PRESS_LEVEL.store(0, Relaxed);
            redraw();
            SetLayeredWindowAttributes(hwnd, 0, PANEL_OPEN_ALPHA, LWA_ALPHA);
            SetForegroundWindow(hwnd);
        } else {
            ShowWindow(hwnd, SW_HIDE);
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                style | WS_EX_NOACTIVATE as isize | WS_EX_TRANSPARENT as isize,
            );
            set_rounded_region(hwnd, HINT_WIDTH, HINT_HEIGHT, 16);
            SetLayeredWindowAttributes(hwnd, 0, 242, LWA_ALPHA);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                (GetSystemMetrics(SM_CXSCREEN) - HINT_WIDTH - 24).max(0),
                (GetSystemMetrics(SM_CYSCREEN) - HINT_HEIGHT - 64).max(0),
                HINT_WIDTH,
                HINT_HEIGHT,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            crate::log("preset panel: closed; in-game hint and toast are disabled");
            let previous = PREVIOUS_FOREGROUND.load(Relaxed) as HWND;
            if !previous.is_null() {
                SetForegroundWindow(previous);
            }
        }
    }
    if open {
        request_input_hook_sync();
    } else {
        redraw();
    }
}

pub fn toggle() {
    set_open(!is_open());
}

pub fn redraw() {
    let hwnd = HWND_VALUE.load(Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    unsafe {
        InvalidateRect(hwnd, std::ptr::null(), 0);
        UpdateWindow(hwnd);
    }
}

/// Starts the overlay window once. The thread owns only the window and paints from the
/// atomics/getters in `settings`; it never calls the game or the composer.
pub fn start() {
    if STARTED.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(run_window);
}

fn run_window() {
    HOOK_OWNER_THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
    let class = wide("MandyLovePresetPanel");
    let title = wide("Mandy 衣柜");
    let toast_class = wide("MandyLoveOutfitToast");
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
    };
    let toast_wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(toast_window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: toast_class.as_ptr(),
    };
    unsafe {
        RegisterClassW(&wc);
        RegisterClassW(&toast_wc);
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let toast = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            toast_class.as_ptr(),
            wide("获得服装").as_ptr(),
            WS_POPUP,
            (screen_w - TOAST_WIDTH - 24).max(0),
            (screen_h - TOAST_HEIGHT - 120).max(0),
            TOAST_WIDTH,
            TOAST_HEIGHT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if !toast.is_null() {
            TOAST_HWND.store(toast as isize, Relaxed);
            set_rounded_region(toast, TOAST_WIDTH, TOAST_HEIGHT, 18);
            SetLayeredWindowAttributes(toast, 0, 245, LWA_ALPHA);
            SetTimer(toast, TOAST_TIMER_ID, PANEL_POLL_MS, None);
            ShowWindow(toast, SW_HIDE);
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            (screen_w - HINT_WIDTH - 24).max(0),
            (screen_h - HINT_HEIGHT - 64).max(0),
            HINT_WIDTH,
            HINT_HEIGHT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            crate::log("preset panel: the overlay window could not be created");
            HOOK_OWNER_THREAD.store(0, Relaxed);
            return;
        }
        HWND_VALUE.store(hwnd as isize, Relaxed);
        set_rounded_region(hwnd, HINT_WIDTH, HINT_HEIGHT, 16);
        SetLayeredWindowAttributes(hwnd, 0, 238, LWA_ALPHA);
        let timer = SetTimer(hwnd, PANEL_TIMER_ID, PANEL_POLL_MS, None);
        if timer == 0 {
            crate::log("preset panel: the independent '=' key timer could not be created");
        }
        // Keep this top-level window hidden until the game has presented frames. Vodka chooses
        // the first visible top-level window of the process as its presentation target; showing
        // this hint too early makes the game swap chain render into the 620x54 hint window.
        ShowWindow(hwnd, SW_HIDE);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let got = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if got == -1 || got == 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        uninstall_input_hooks();
        OPEN.store(false, Relaxed);
        crate::wears::set_panel_input_blocked(false);
        HOOK_OWNER_THREAD.store(0, Relaxed);
        HWND_VALUE.store(0, Relaxed);
    }
}

fn foreground_is_this_process() -> bool {
    let mut pid = 0u32;
    // SAFETY: plain Win32 queries; `pid` is ours.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

/// Polls `=` on the overlay's own UI thread. This does not depend on game frames or on a key
/// release being observed while the modal panel owns the foreground.
fn should_toggle_panel_from_poll(
    panel_open: bool,
    foreground_is_vodka: bool,
    key_down: bool,
    previously_down: bool,
) -> bool {
    key_down && !previously_down && (panel_open || foreground_is_vodka)
}

fn poll_panel_key() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_OEM_PLUS};

    expire_toast();
    // SAFETY: plain Win32 query.
    let down = unsafe { GetAsyncKeyState(VK_OEM_PLUS as i32) } as u16 & 0x8000 != 0;
    let was_down = PANEL_KEY_DOWN.swap(down, Relaxed);
    if should_toggle_panel_from_poll(
        OPEN.load(Relaxed),
        foreground_is_this_process(),
        down,
        was_down,
    ) {
        toggle();
    }
}

struct BufferedPaint {
    hwnd: HWND,
    ps: PAINTSTRUCT,
    target: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    width: i32,
    height: i32,
}

impl BufferedPaint {
    unsafe fn begin(hwnd: HWND, width: i32, height: i32) -> (Self, HDC) {
        let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
        let target = unsafe { BeginPaint(hwnd, &mut ps) };
        let memory = unsafe { CreateCompatibleDC(target) };
        let mut bitmap = std::ptr::null_mut();
        let mut old_bitmap = std::ptr::null_mut();
        let mut draw = target;

        if !memory.is_null() {
            let candidate = unsafe { CreateCompatibleBitmap(target, width, height) };
            if !candidate.is_null() {
                let previous = unsafe { SelectObject(memory, candidate) };
                if !previous.is_null() && previous as isize != -1 {
                    bitmap = candidate;
                    old_bitmap = previous;
                    draw = memory;
                } else {
                    unsafe { DeleteObject(candidate) };
                }
            }
        }

        (
            Self {
                hwnd,
                ps,
                target,
                memory,
                bitmap,
                old_bitmap,
                width,
                height,
            },
            draw,
        )
    }

    unsafe fn finish(self) {
        if !self.bitmap.is_null() {
            unsafe {
                BitBlt(
                    self.target,
                    0,
                    0,
                    self.width,
                    self.height,
                    self.memory,
                    0,
                    0,
                    SRCCOPY,
                );
                SelectObject(self.memory, self.old_bitmap);
                DeleteObject(self.bitmap);
            }
        }
        if !self.memory.is_null() {
            unsafe { DeleteDC(self.memory) };
        }
        unsafe { EndPaint(self.hwnd, &self.ps) };
    }
}

unsafe fn paint_toast(hwnd: HWND) {
    let (frame, hdc) = unsafe { BufferedPaint::begin(hwnd, TOAST_WIDTH, TOAST_HEIGHT) };
    let title_font = unsafe { make_font(15, FW_SEMIBOLD) };
    let body_font = unsafe { make_font(20, FW_NORMAL) };
    let message = shorten(&TOAST_TEXT.lock().unwrap_or_else(|e| e.into_inner()), 24);
    unsafe {
        let rect = RECT {
            left: 0,
            top: 0,
            right: TOAST_WIDTH,
            bottom: TOAST_HEIGHT,
        };
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        round_rect_colored(hdc, rect, 16, rgb(37, 30, 46), GOLD_DIM, 2);
        let badge = RECT {
            left: 18,
            top: 18,
            right: 54,
            bottom: 54,
        };
        round_rect_colored(hdc, badge, 12, SUCCESS_BG, SUCCESS, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: 29,
                top: 29,
                right: 43,
                bottom: 43,
            },
            SUCCESS,
        );
        SetBkMode(hdc, TRANSPARENT as i32);
        text_in_rect(
            hdc,
            RECT {
                left: 68,
                top: 8,
                right: 502,
                bottom: 28,
            },
            "已获得新服装",
            title_font,
            GOLD_BRIGHT,
            false,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 68,
                top: 27,
                right: 502,
                bottom: 66,
            },
            &message,
            body_font,
            TEXT,
            false,
        );
        DeleteObject(title_font);
        DeleteObject(body_font);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
    }
    unsafe { frame.finish() };
}

unsafe extern "system" fn toast_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            unsafe { paint_toast(hwnd) };
            0
        }
        WM_ERASEBKGND => 1,
        WM_TIMER if wparam == TOAST_TIMER_ID => {
            expire_toast();
            0
        }
        WM_DESTROY => {
            TOAST_HWND.store(0, Relaxed);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn should_block_panel_input(panel_open: bool, foreground_is_ours: bool) -> bool {
    panel_open && foreground_is_ours
}

fn panel_double_click(
    previous: Option<PanelClick>,
    current: PanelClick,
    interval: Duration,
    halo_x: i32,
    halo_y: i32,
) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    if current.target == NO_HOVER || previous.target != current.target {
        return false;
    }
    let Some(elapsed) = current.down_at.checked_duration_since(previous.down_at) else {
        return false;
    };
    let max_x = (halo_x.max(1) / 2) as i64;
    let max_y = (halo_y.max(1) / 2) as i64;
    elapsed <= interval
        && (i64::from(current.x) - i64::from(previous.x)).abs() <= max_x
        && (i64::from(current.y) - i64::from(previous.y)).abs() <= max_y
}

fn install_input_hooks() {
    let mut module = std::ptr::null_mut();
    let got_module = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            mouse_hook_proc as *const () as *const u16,
            &mut module,
        )
    } != 0;
    if !got_module {
        module = std::ptr::null_mut();
    }
    if MOUSE_HOOK.load(Relaxed) == 0 {
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), module, 0) };
        if hook.is_null() {
            crate::log(&format!(
                "preset panel: low-level mouse guard failed (error {})",
                unsafe { GetLastError() }
            ));
        } else {
            MOUSE_HOOK.store(hook as isize, Relaxed);
        }
    }
    if KEYBOARD_HOOK.load(Relaxed) == 0 {
        let hook =
            unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), module, 0) };
        if hook.is_null() {
            crate::log(&format!(
                "preset panel: low-level keyboard guard failed (error {})",
                unsafe { GetLastError() }
            ));
        } else {
            KEYBOARD_HOOK.store(hook as isize, Relaxed);
        }
    }
    if MOUSE_HOOK.load(Relaxed) != 0 || KEYBOARD_HOOK.load(Relaxed) != 0 {
        crate::log("preset panel: modal input guard installed");
    }
}

fn uninstall_input_hooks() {
    let mouse = MOUSE_HOOK.swap(0, Relaxed);
    let keyboard = KEYBOARD_HOOK.swap(0, Relaxed);
    if mouse != 0 {
        unsafe {
            UnhookWindowsHookEx(mouse as _);
        }
    }
    if keyboard != 0 {
        unsafe {
            UnhookWindowsHookEx(keyboard as _);
        }
    }
    if mouse != 0 || keyboard != 0 {
        crate::log("preset panel: modal input guard released");
    }
}

fn sync_input_hooks() {
    if OPEN.load(Relaxed) {
        if HOOK_SYNC_DONE.swap(true, Relaxed) {
            return;
        }
        install_input_hooks();
    } else {
        HOOK_SYNC_DONE.store(true, Relaxed);
        uninstall_input_hooks();
    }
}

fn request_input_hook_sync() {
    let hwnd = HWND_VALUE.load(Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    let owner = HOOK_OWNER_THREAD.load(Relaxed);
    if owner != 0 && unsafe { GetCurrentThreadId() } == owner {
        sync_input_hooks();
    } else {
        unsafe {
            PostMessageW(hwnd, WM_APP_SYNC_INPUT_HOOK, 0, 0);
        }
    }
}

fn queue_panel_mouse_event(is_down: bool, x: i32, y: i32) {
    let hwnd = HWND_VALUE.load(Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    if let Ok(mut events) = PANEL_MOUSE_EVENTS.lock() {
        if events.len() < 32 {
            events.push_back(PanelMouseEvent {
                is_down,
                x,
                y,
                at: Instant::now(),
            });
        }
    }
    unsafe {
        PostMessageW(hwnd, WM_APP_PANEL_MOUSE, 0, 0);
    }
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0
        && should_block_panel_input(OPEN.load(Relaxed), foreground_is_this_process())
        && lparam != 0
    {
        let event = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        match wparam as u32 {
            WM_LBUTTONDOWN => queue_panel_mouse_event(true, event.pt.x, event.pt.y),
            WM_LBUTTONUP => queue_panel_mouse_event(false, event.pt.x, event.pt.y),
            // Swallowing movement freezes the Windows cursor too. Let the pointer move normally;
            // the panel is foreground and the game-side control lock (with corrected lower-case
            // hashes) suppresses camera look while buttons and wheel remain intercepted here.
            WM_MOUSEMOVE => {
                return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
            }
            _ => {}
        }
        // Buttons and wheel are consumed while the modal panel is visible. Left-button events are
        // routed through the private queue above, so the game receives no attack or click input.
        return 1;
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0
        && should_block_panel_input(OPEN.load(Relaxed), foreground_is_this_process())
        && lparam != 0
    {
        let message = wparam as u32;
        let key = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let key_up = matches!(message, WM_KEYUP | WM_SYSKEYUP);
        let panel_key = matches!(key.vkCode, x if x == VK_ESCAPE as u32 || x == VK_OEM_PLUS as u32);
        if !key_up && !panel_key {
            return 1;
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn drain_panel_mouse_events(hwnd: HWND) {
    if !OPEN.load(Relaxed) {
        if let Ok(mut events) = PANEL_MOUSE_EVENTS.lock() {
            events.clear();
        }
        return;
    }
    let events: Vec<PanelMouseEvent> = PANEL_MOUSE_EVENTS
        .lock()
        .map(|mut queue| queue.drain(..).collect())
        .unwrap_or_default();
    for event in events {
        if !OPEN.load(Relaxed) {
            break;
        }
        let mut point = POINT {
            x: event.x,
            y: event.y,
        };
        unsafe {
            ScreenToClient(hwnd, &mut point);
        }
        let inside = point.x >= 0 && point.y >= 0 && point.x < WIDTH && point.y < HEIGHT;
        if event.is_down {
            if inside {
                MOUSE_DOWN.store(true, Relaxed);
                PANEL_MOUSE_DOWN_INSIDE.store(true, Relaxed);
                *PANEL_DOWN_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(event.at);
                set_pointer(point.x, point.y, true);
                unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            } else {
                MOUSE_DOWN.store(false, Relaxed);
                PANEL_MOUSE_DOWN_INSIDE.store(false, Relaxed);
                *PANEL_DOWN_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            continue;
        }
        MOUSE_DOWN.store(false, Relaxed);
        let pressed_inside = PANEL_MOUSE_DOWN_INSIDE.swap(false, Relaxed);
        let down_at = PANEL_DOWN_AT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or(event.at);
        if !pressed_inside || !inside {
            *LAST_PANEL_CLICK.lock().unwrap_or_else(|e| e.into_inner()) = None;
            set_pointer(point.x, point.y, inside);
            continue;
        }
        let target = hover_target_at(point.x, point.y);
        let current = PanelClick {
            down_at,
            x: point.x,
            y: point.y,
            target,
        };
        let previous = *LAST_PANEL_CLICK.lock().unwrap_or_else(|e| e.into_inner());
        let double_click = panel_double_click(
            previous,
            current,
            Duration::from_millis(unsafe { GetDoubleClickTime() } as u64),
            unsafe { GetSystemMetrics(SM_CXDOUBLECLK) },
            unsafe { GetSystemMetrics(SM_CYDOUBLECLK) },
        );
        *LAST_PANEL_CLICK.lock().unwrap_or_else(|e| e.into_inner()) =
            (!double_click).then_some(current);
        set_pointer(point.x, point.y, true);
        clicked(point.x, point.y, double_click);
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        if !OPEN.load(Relaxed) {
            break;
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            unsafe { paint(hwnd) };
            0
        }
        WM_MOUSEMOVE => {
            if OPEN.load(Relaxed) {
                let x = (lparam as u16 as i16) as i32;
                let y = ((lparam >> 16) as u16 as i16) as i32;
                let before = (
                    HOVER_TARGET.load(Relaxed),
                    HOVER_LEVEL.load(Relaxed),
                    PRESS_LEVEL.load(Relaxed),
                );
                set_pointer(x, y, true);
                let after = (
                    HOVER_TARGET.load(Relaxed),
                    HOVER_LEVEL.load(Relaxed),
                    PRESS_LEVEL.load(Relaxed),
                );
                if before != after {
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            if OPEN.load(Relaxed) {
                let x = (lparam as u16 as i16) as i32;
                let y = ((lparam >> 16) as u16 as i16) as i32;
                MOUSE_DOWN.store(true, Relaxed);
                set_pointer(x, y, true);
                update_motion(hover_target_at(x, y));
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            MOUSE_DOWN.store(false, Relaxed);
            if OPEN.load(Relaxed) && !DOUBLE_CLICK_SUPPRESS_UP.swap(false, Relaxed) {
                let x = (lparam as u16 as i16) as i32;
                let y = ((lparam >> 16) as u16 as i16) as i32;
                set_pointer(x, y, true);
                clicked(x, y, false);
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            MOUSE_DOWN.store(false, Relaxed);
            if OPEN.load(Relaxed) {
                let x = (lparam as u16 as i16) as i32;
                let y = ((lparam >> 16) as u16 as i16) as i32;
                set_pointer(x, y, true);
                DOUBLE_CLICK_SUPPRESS_UP.store(true, Relaxed);
                clicked(x, y, true);
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
            0
        }
        WM_KEYDOWN => {
            // The panel is modal. Escape is the only keyboard action; all operations are
            // visible buttons, so no game key has to double as an invisible shortcut.
            if wparam == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE as usize {
                set_open(false);
            } else if wparam
                == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_OEM_PLUS as usize
                && !PANEL_KEY_DOWN.swap(true, Relaxed)
            {
                // Toggle directly when the panel owns keyboard input, so '=' closes immediately
                // even if a timer tick is delayed. Shared key state prevents a reopen.
                set_open(false);
            }
            0
        }
        WM_KEYUP => {
            if wparam == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_OEM_PLUS as usize {
                PANEL_KEY_DOWN.store(false, Relaxed);
            }
            0
        }
        WM_APP_SYNC_INPUT_HOOK => {
            sync_input_hooks();
            0
        }
        WM_APP_PANEL_MOUSE => {
            drain_panel_mouse_events(hwnd);
            0
        }
        WM_TIMER if wparam == PANEL_TIMER_ID => {
            sync_input_hooks();
            poll_panel_key();
            animate_panel(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_DESTROY => {
            OPEN.store(false, Relaxed);
            crate::wears::set_panel_input_blocked(false);
            uninstall_input_hooks();
            PANEL_MOUSE_EVENTS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            unsafe {
                KillTimer(hwnd, PANEL_TIMER_ID);
            }
            HWND_VALUE.store(0, Relaxed);
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn slot_at(x: i32, y: i32) -> Option<usize> {
    let first = page() * PAGE_SLOTS;
    let end = (first + PAGE_SLOTS).min(PANEL_SLOTS);
    for slot in first..end {
        let visible = slot - first;
        let col = (visible % SLOT_COLS) as i32;
        let row = (visible / SLOT_COLS) as i32;
        let left = SLOT_X + col * (SLOT_W + SLOT_GAP_X);
        let top = SLOT_Y + row * (SLOT_H + SLOT_GAP_Y);
        if x >= left && x < left + SLOT_W && y >= top && y < top + SLOT_H {
            return Some(slot);
        }
    }
    None
}

fn tab_at(x: i32, y: i32) -> Option<PanelTab> {
    if !(TAB_Y..TAB_Y + TAB_H).contains(&y) {
        return None;
    }
    if (180..180 + TAB_W).contains(&x) {
        return Some(PanelTab::Wardrobe);
    }
    if (500..500 + TAB_W).contains(&x) {
        return Some(PanelTab::Protagonist);
    }
    None
}

fn page_at(x: i32, y: i32) -> Option<usize> {
    if y < PAGE_NAV_Y || y >= PAGE_NAV_Y + PAGE_NAV_H {
        return None;
    }
    if (40..136).contains(&x) {
        return Some(page().saturating_sub(1));
    }
    if (824..920).contains(&x) {
        return Some((page() + 1).min(PAGES - 1));
    }
    None
}

fn action_at(x: i32, y: i32) -> Option<PanelAction> {
    let buttons = [
        (24, ACTION_ROW_Y, 172, ACTION_H, PanelAction::Apply),
        (204, ACTION_ROW_Y, 172, ACTION_H, PanelAction::Naked),
        (384, ACTION_ROW_Y, 172, ACTION_H, PanelAction::Restore),
        (564, ACTION_ROW_Y, 172, ACTION_H, PanelAction::SetDefault),
        (744, ACTION_ROW_Y, 172, ACTION_H, PanelAction::Close),
    ];
    buttons
        .into_iter()
        .find_map(|(left, top, width, height, action)| {
            (x >= left && x < left + width && y >= top && y < top + height).then_some(action)
        })
}

const fn tab_motion(tab: PanelTab) -> isize {
    100 + tab as isize
}

const fn page_motion(page: usize) -> isize {
    200 + page as isize
}

const fn slot_motion(slot: usize) -> isize {
    SLOT_MOTION_BASE + slot as isize
}

fn action_motion(action: PanelAction) -> isize {
    2000 + action.code()
}

fn card_motion(action: PanelAction) -> isize {
    CARD_MOTION_BASE + action.code()
}

const fn photo_motion(button: usize) -> isize {
    4000 + button as isize
}

fn hover_target_at(x: i32, y: i32) -> isize {
    if let Some(tab) = tab_at(x, y) {
        return tab_motion(tab);
    }
    if panel_tab() == PanelTab::Protagonist {
        if let Some(photo) = photos::current() {
            if let Some(button) = photo_button(x, y) {
                let enabled = match button {
                    0..=2 => true,
                    3 | 4 => photos::get(photo).is_some(),
                    _ => false,
                };
                if enabled {
                    return photo_motion(button);
                }
            }
        }
        if let Some(action) = protagonist_control_at(x, y) {
            return card_motion(action);
        }
        return NO_HOVER;
    }
    if let Some(target) = page_at(x, y) {
        return page_motion(target);
    }
    if let Some(slot) = slot_at(x, y) {
        return slot_motion(slot);
    }
    action_at(x, y).map_or(NO_HOVER, action_motion)
}

fn stable_hover_target() -> Option<isize> {
    if !OPEN.load(Relaxed) {
        return None;
    }
    let target = HOVER_TARGET.load(Relaxed);
    if target == NO_HOVER {
        return None;
    }
    let held = HOVER_SINCE.lock().ok()?;
    (*held)
        .filter(|(held_target, since)| {
            *held_target == target && hover_prefetch_ready(*since, Instant::now())
        })
        .map(|(held_target, _)| held_target)
}

fn hover_prefetch_ready(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) >= HOVER_PREFETCH_DELAY
}

/// A wardrobe slot that has been under the cursor long enough to be worth prefetching.
pub(crate) fn hovered_outfit_slot() -> Option<usize> {
    if panel_tab() != PanelTab::Wardrobe {
        return None;
    }
    let target = stable_hover_target()?;
    let slot = target.checked_sub(SLOT_MOTION_BASE)?;
    (0..PANEL_SLOTS as isize)
        .contains(&slot)
        .then_some(slot as usize)
}

/// A fixed/model-slot card that has been under the cursor long enough to prefetch.
pub(crate) fn hovered_protagonist_action() -> Option<PanelAction> {
    if panel_tab() != PanelTab::Protagonist {
        return None;
    }
    let target = stable_hover_target()?;
    let code = target.checked_sub(CARD_MOTION_BASE)?;
    PanelAction::from_code(code).filter(|action| action.character_id().is_some())
}

fn update_motion(target: isize) {
    let previous = HOVER_TARGET.load(Relaxed);
    if previous != target {
        *HOVER_SINCE.lock().unwrap_or_else(|e| e.into_inner()) =
            (target != NO_HOVER).then(|| (target, Instant::now()));
        HOVER_TARGET.store(target, Relaxed);
        HOVER_LEVEL.store(if target == NO_HOVER { 0 } else { 36 }, Relaxed);
        PRESS_LEVEL.store(0, Relaxed);
    } else if target != NO_HOVER {
        let _ = HOVER_LEVEL.try_update(Relaxed, Relaxed, |level| Some(level.saturating_add(48)));
    } else {
        HOVER_LEVEL.store(0, Relaxed);
    }
    if target != NO_HOVER && MOUSE_DOWN.load(Relaxed) {
        let _ = PRESS_LEVEL.try_update(Relaxed, Relaxed, |level| Some(level.saturating_add(78)));
    } else {
        let _ = PRESS_LEVEL.try_update(Relaxed, Relaxed, |level| Some(level.saturating_sub(64)));
    }
}

fn set_pointer(x: i32, y: i32, inside: bool) {
    POINTER_X.store(x as isize, Relaxed);
    POINTER_Y.store(y as isize, Relaxed);
    POINTER_INSIDE.store(inside, Relaxed);
    let target = if OPEN.load(Relaxed) && inside {
        hover_target_at(x, y)
    } else {
        NO_HOVER
    };
    update_motion(target);
}

fn refresh_pointer_from_system(hwnd: HWND) {
    if !OPEN.load(Relaxed) {
        set_pointer(0, 0, false);
        return;
    }
    let mut point = POINT { x: 0, y: 0 };
    let ok = unsafe { GetCursorPos(&mut point) };
    if ok == 0 {
        set_pointer(0, 0, false);
        return;
    }
    let _ = unsafe { ScreenToClient(hwnd, &mut point) };
    let inside = point.x >= 0 && point.y >= 0 && point.x < WIDTH && point.y < HEIGHT;
    set_pointer(point.x, point.y, inside);
}

fn animate_panel(hwnd: HWND) {
    if !OPEN.load(Relaxed) {
        return;
    }
    let before_target = HOVER_TARGET.load(Relaxed);
    let before_hover = HOVER_LEVEL.load(Relaxed);
    let before_press = PRESS_LEVEL.load(Relaxed);
    refresh_pointer_from_system(hwnd);
    let mut repaint = before_target != HOVER_TARGET.load(Relaxed)
        || before_hover != HOVER_LEVEL.load(Relaxed)
        || before_press != PRESS_LEVEL.load(Relaxed);
    repaint |= selection_pulse() > 0
        || (HOVER_LEVEL.load(Relaxed) > 0 && HOVER_LEVEL.load(Relaxed) < 255)
        || PRESS_LEVEL.load(Relaxed) > 0;
    if repaint {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

fn protagonist_card_rect(index: usize) -> (i32, i32, i32, i32) {
    let column = index as i32 % PROTAGONIST_CARD_COLS;
    let row = index as i32 / PROTAGONIST_CARD_COLS;
    (
        PROTAGONIST_CARD_X + column * (PROTAGONIST_CARD_W + PROTAGONIST_CARD_GAP_X),
        PROTAGONIST_CARD_Y + row * (PROTAGONIST_CARD_H + PROTAGONIST_CARD_GAP_Y),
        PROTAGONIST_CARD_W,
        PROTAGONIST_CARD_H,
    )
}

fn protagonist_control_at_page(x: i32, y: i32, page: usize) -> Option<PanelAction> {
    protagonist_cards_on_page(page)
        .iter()
        .enumerate()
        .find_map(|(index, &(action, ..))| {
            let (left, top, width, height) = protagonist_card_rect(index);
            (x >= left && x < left + width && y >= top && y < top + height).then_some(action)
        })
        .or_else(|| {
            (x >= 730 && x < 940 && y >= 440 && y < 440 + ACTION_H).then_some(PanelAction::Close)
        })
}

fn protagonist_control_at(x: i32, y: i32) -> Option<PanelAction> {
    protagonist_control_at_page(x, y, protagonist_page())
}

#[cfg(test)]
fn protagonist_nav_at_page(_x: i32, _y: i32, _page: usize) -> Option<usize> {
    None
}

fn clicked(x: i32, y: i32, double_click: bool) {
    if let Some(tab) = tab_at(x, y) {
        set_panel_tab(tab);
        set_status(match tab {
            PanelTab::Wardrobe => "整套服装 · 单击选中 · 双击穿戴",
            PanelTab::Protagonist => "人物模型 · 单击选中 · 双击切换",
        });
        redraw();
        return;
    }
    if panel_tab() == PanelTab::Protagonist {
        if let Some(i) = photos::current() {
            if let Some(b) = photo_button(x, y) {
                let action = match b {
                    0 => PanelAction::SearchPhoto(i),
                    1 => {
                        photos::next();
                        redraw();
                        return;
                    }
                    2 => PanelAction::ConfirmPhoto(i),
                    3 if photos::get(i).is_some() => PanelAction::SelectPhoto(i),
                    4 if photos::get(i).is_some() => PanelAction::DeletePhoto(i),
                    _ => {
                        set_status("此槽尚未保存模型");
                        return;
                    }
                };
                // Ordinary buttons are already activated by the first WM_LBUTTONUP of a double
                // click; ignore the follow-up WM_LBUTTONDBLCLK so Delete/Confirm/Search cannot
                // run twice. Only the custom model card itself applies on the double-click event.
                if double_click && !matches!(action, PanelAction::SelectPhoto(_)) {
                    return;
                }
                if let PanelAction::SelectPhoto(i) = action {
                    SELECTED_PROTAGONIST.store(action.code() as u8, Relaxed);
                    photos::focus(i);
                    let name = photos::SLOTS[i].1;
                    if double_click {
                        ACTION.store(action.code(), Relaxed);
                        set_status(format!("正在应用 {name}"));
                        set_open(false);
                    } else {
                        bump_selection();
                        set_status(format!("已选 {name} · 双击应用"));
                        redraw();
                    }
                    return;
                }
                ACTION.store(action.code(), Relaxed);
                if matches!(action, PanelAction::DeletePhoto(_)) {
                    set_status("正在删除槽位");
                    set_open(false);
                }
                return;
            }
        }
        if let Some(action) = protagonist_control_at(x, y) {
            if action == PanelAction::Close {
                set_open(false);
                return;
            }
            if let PanelAction::SelectPhoto(i) = action {
                SELECTED_PROTAGONIST.store(action.code() as u8, Relaxed);
                photos::focus(i);
                if photos::get(i).is_none() {
                    bump_selection();
                    set_status(format!("已选 {} · 空槽", photos::SLOTS[i].1));
                    redraw();
                    return;
                }
                let name = photos::SLOTS[i].1;
                if !double_click {
                    bump_selection();
                    set_status(format!("已选 {name} · 双击应用"));
                    redraw();
                    return;
                }
                ACTION.store(action.code(), Relaxed);
                set_status(format!("正在应用 {name}"));
                set_open(false);
                return;
            }
            let Some(name) = action.character_name() else {
                return;
            };
            SELECTED_PROTAGONIST.store(action.code() as u8, Relaxed);
            if !double_click {
                bump_selection();
                set_status(format!("已选 {name} · 双击切换"));
                redraw();
                return;
            }
            ACTION.store(action.code(), Relaxed);
            set_status(format!("正在切换 {name}"));
            set_open(false);
        }
        return;
    }
    if let Some(target) = page_at(x, y) {
        show_page(target);
        bump_selection();
        set_status(format!("衣橱 · 第 {}/{} 页", target + 1, PAGES));
        redraw();
        return;
    }
    if let Some(slot) = slot_at(x, y) {
        SELECTED_SLOT.store(slot as isize, Relaxed);
        bump_selection();
        if double_click {
            if entry_filled(slot) {
                ACTION.store(PanelAction::Apply.code(), Relaxed);
                set_status(format!("正在应用 {}", entry_label(slot)));
                // Hide immediately; the game thread consumes the queued action without
                // waiting for the modal window's next frame.
                set_open(false);
            } else {
                set_status(format!("{} 正在加载", entry_label(slot)));
            }
        } else {
            set_status(format!("已选 {} · 双击穿戴", entry_label(slot)));
        }
        return;
    }
    if let Some(action) = action_at(x, y) {
        if action == PanelAction::Close {
            set_open(false);
            return;
        }
        ACTION.store(action.code(), Relaxed);
        if matches!(action, PanelAction::Apply | PanelAction::SetDefault) {
            set_status(if action == PanelAction::SetDefault {
                "正在保存默认服装"
            } else {
                "正在应用所选服装"
            });
            set_open(false);
        }
    }
}

unsafe fn text_in_rect(
    hdc: HDC,
    mut rect: RECT,
    value: &str,
    font: HFONT,
    color: u32,
    centered: bool,
) {
    if value.is_empty() {
        return;
    }
    unsafe {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let mut encoded = value.encode_utf16().collect::<Vec<_>>();
        DrawTextW(
            hdc,
            encoded.as_mut_ptr(),
            encoded.len() as i32,
            &mut rect,
            DT_SINGLELINE
                | DT_VCENTER
                | DT_END_ELLIPSIS
                | if centered { DT_CENTER } else { DT_LEFT },
        );
        SelectObject(hdc, old);
    }
}

unsafe fn round_rect_colored(
    hdc: HDC,
    rect: RECT,
    radius: i32,
    fill: u32,
    border: u32,
    border_width: i32,
) {
    unsafe {
        SetDCBrushColor(hdc, fill);
        let effective_border = if border == NO_BORDER { fill } else { border };
        if border_width <= 1 {
            SetDCPenColor(hdc, effective_border);
            RoundRect(
                hdc,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                radius * 2,
                radius * 2,
            );
        } else {
            let pen = CreatePen(PS_SOLID as i32, border_width, effective_border);
            if !pen.is_null() {
                let old = SelectObject(hdc, pen);
                RoundRect(
                    hdc,
                    rect.left + border_width / 2,
                    rect.top + border_width / 2,
                    rect.right - border_width / 2,
                    rect.bottom - border_width / 2,
                    radius * 2,
                    radius * 2,
                );
                SelectObject(hdc, old);
                DeleteObject(pen);
            } else {
                RoundRect(
                    hdc,
                    rect.left,
                    rect.top,
                    rect.right,
                    rect.bottom,
                    radius * 2,
                    radius * 2,
                );
            }
        }
    }
}

unsafe fn ellipse_colored(hdc: HDC, rect: RECT, fill: u32) {
    unsafe {
        SetDCBrushColor(hdc, fill);
        SetDCPenColor(hdc, fill);
        windows_sys::Win32::Graphics::Gdi::Ellipse(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
        );
    }
}

fn gradient_vertex(x: i32, y: i32, color: u32) -> TRIVERTEX {
    TRIVERTEX {
        x,
        y,
        Red: (((color & 0xff) as u16) << 8) | ((color & 0xff) as u16),
        Green: ((((color >> 8) & 0xff) as u16) << 8) | (((color >> 8) & 0xff) as u16),
        Blue: ((((color >> 16) & 0xff) as u16) << 8) | (((color >> 16) & 0xff) as u16),
        Alpha: 0xffff,
    }
}

unsafe fn fill_vertical_gradient(hdc: HDC, rect: RECT, top: u32, bottom: u32) {
    let vertices = [
        gradient_vertex(rect.left, rect.top, top),
        gradient_vertex(rect.right, rect.bottom, bottom),
    ];
    let gradient_rect = GRADIENT_RECT {
        UpperLeft: 0,
        LowerRight: 1,
    };
    let ok = unsafe {
        GdiGradientFill(
            hdc,
            vertices.as_ptr(),
            vertices.len() as u32,
            (&gradient_rect as *const GRADIENT_RECT).cast(),
            1,
            GRADIENT_FILL_RECT_V,
        )
    };
    if ok == 0 {
        unsafe {
            round_rect_colored(hdc, rect, 0, top, NO_BORDER, 1);
        }
    }
}

unsafe fn make_font(height: i32, weight: u32) -> HFONT {
    let face = wide("幼圆");
    let font = unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            u32::from(CLEARTYPE_QUALITY),
            u32::from(DEFAULT_PITCH | FF_DONTCARE),
            face.as_ptr(),
        )
    };
    if !font.is_null() {
        return font;
    }
    let fallback = wide("Microsoft YaHei UI");
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            u32::from(CLEARTYPE_QUALITY),
            u32::from(DEFAULT_PITCH | FF_DONTCARE),
            fallback.as_ptr(),
        )
    }
}

unsafe fn paint_tabs(hdc: HDC, font: HFONT, _white: u32, _muted: u32) {
    let pulse = selection_pulse();
    for (left, tab, label) in [
        (180, PanelTab::Wardrobe, "整套服装"),
        (500, PanelTab::Protagonist, "人物模型"),
    ] {
        let selected = panel_tab() == tab;
        let (hover, press) = interaction_levels(tab_motion(tab));
        let mut fill = if selected {
            mix_color(SURFACE_SELECTED, SURFACE_PRIMARY_HOVER, hover / 3)
        } else {
            mix_color(SURFACE_BUTTON, SURFACE_BUTTON_HOVER, hover)
        };
        fill = mix_color(fill, INK_PRESSED, press / 5);
        let border = if selected {
            mix_color(GOLD, GOLD_BRIGHT, pulse.max(hover / 2))
        } else {
            mix_color(BORDER, BORDER_HOVER, hover)
        };
        let rect = RECT {
            left,
            top: TAB_Y,
            right: left + TAB_W,
            bottom: TAB_Y + TAB_H,
        };
        unsafe {
            round_rect_colored(hdc, rect, 16, fill, border, if selected { 2 } else { 1 });
            let text_color = if selected {
                mix_color(TEXT, GOLD_BRIGHT, hover / 3)
            } else {
                mix_color(TEXT_MUTED, TEXT, hover)
            };
            text_in_rect(hdc, rect, label, font, text_color, true);
            if selected {
                let underline = RECT {
                    left: left + 122,
                    top: TAB_Y + TAB_H - 5,
                    right: left + TAB_W - 122,
                    bottom: TAB_Y + TAB_H - 3,
                };
                round_rect_colored(hdc, underline, 1, GOLD_BRIGHT, NO_BORDER, 1);
            }
        }
    }
}

const PHOTO_BUTTONS: [&str; 5] = ["查找", "下一人", "保存", "应用", "删除"];
fn photo_button(x: i32, y: i32) -> Option<usize> {
    (0..5)
        .find(|&i| {
            let left = 24 + 180 * i;
            (left..left + 172).contains(&x) && (376..420).contains(&y)
        })
        .map(|i| i as usize)
}
unsafe fn paint_protagonist_page(
    hdc: HDC,
    title_font: HFONT,
    body_font: HFONT,
    small_font: HFONT,
    detail_font: HFONT,
    _white: u32,
    _muted: u32,
    _green: u32,
) {
    let selected = settings::character(0);
    let selected_custom = settings::custom_model();
    let current_label = selected_custom
        .and_then(|slot| photos::SLOTS.get(slot).map(|row| row.1))
        .unwrap_or(match selected.id {
            "mandy" => "Mandy",
            "vicki" => "Vicki",
            "bailey" => "Bailey Moore",
            "lucia" => "原版露西亚",
            _ => selected.name,
        });
    let page = protagonist_page();
    let pulse = selection_pulse();
    unsafe {
        round_rect_colored(
            hdc,
            RECT {
                left: 34,
                top: 18,
                right: 70,
                bottom: 50,
            },
            10,
            SURFACE_SELECTED,
            GOLD,
            2,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 34,
                top: 18,
                right: 70,
                bottom: 50,
            },
            "M",
            title_font,
            GOLD_BRIGHT,
            true,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 82,
                top: 17,
                right: 690,
                bottom: 51,
            },
            "主角造型",
            title_font,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 706,
                top: 23,
                right: 936,
                bottom: 47,
            },
            &format!(
                "已保存 {} / {}",
                (0..photos::SLOTS.len())
                    .filter(|&i| photos::recorded(i))
                    .count(),
                photos::SLOTS.len(),
            ),
            detail_font,
            TEXT_MUTED,
            true,
        );
        let current_pill = RECT {
            left: 34,
            top: 96,
            right: 610,
            bottom: 122,
        };
        round_rect_colored(hdc, current_pill, 13, SURFACE_ACTIVE, BORDER, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: 48,
                top: 104,
                right: 58,
                bottom: 114,
            },
            SUCCESS,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 68,
                top: 96,
                right: 596,
                bottom: 122,
            },
            &format!("当前 · {current_label}    ·    单击选中，双击切换"),
            detail_font,
            TEXT,
            false,
        );

        let focus = photos::current();
        let selected_action = selected_protagonist_action();
        for (index, &(action, id, label, detail)) in
            protagonist_cards_on_page(page).iter().enumerate()
        {
            let (left, top, width, height) = protagonist_card_rect(index);
            let rect = RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            };
            let action_active = match action {
                PanelAction::SelectPhoto(i) => selected_custom == Some(i),
                _ => false,
            };
            let action_selected = selected_action == Some(action);
            let active = action_active || selected.id == id;
            let focused = action_selected
                || matches!(action, PanelAction::SelectPhoto(i) if focus == Some(i));
            let (hover, press) = interaction_levels(card_motion(action));
            let pressed = press / 5;
            let fill = if active {
                mix_color(SURFACE_ACTIVE, SURFACE_BUTTON_HOVER, hover / 2)
            } else if focused {
                mix_color(SURFACE_SELECTED, SURFACE_PRIMARY_HOVER, hover / 3)
            } else {
                mix_color(SURFACE, SURFACE_HOVER, hover)
            };
            let fill = mix_color(fill, INK_PRESSED, pressed);
            let border = if active || focused {
                mix_color(GOLD, GOLD_BRIGHT, pulse.max(hover / 2))
            } else {
                mix_color(BORDER, BORDER_HOVER, hover)
            };
            round_rect_colored(
                hdc,
                rect,
                14,
                fill,
                border,
                if active || focused || hover > 80 {
                    2
                } else {
                    1
                },
            );
            if active || focused {
                let accent = RECT {
                    left: left + 7,
                    top: top + 16,
                    right: left + 10,
                    bottom: top + height - 16,
                };
                round_rect_colored(hdc, accent, 2, GOLD_BRIGHT, NO_BORDER, 1);
            }
            text_in_rect(
                hdc,
                RECT {
                    left: left + 16,
                    top: top + 8,
                    right: left + width - 10,
                    bottom: top + 38,
                },
                label,
                body_font,
                TEXT,
                false,
            );
            text_in_rect(
                hdc,
                RECT {
                    left: left + 16,
                    top: top + 38,
                    right: left + width - 10,
                    bottom: top + 62,
                },
                detail,
                detail_font,
                TEXT_MUTED,
                false,
            );
            let state = if active {
                Some(("使用中", SUCCESS))
            } else if action_selected {
                Some(("已选 · 双击", GOLD_BRIGHT))
            } else if let PanelAction::SelectPhoto(i) = action {
                Some(if photos::recorded(i) {
                    ("已保存", SUCCESS)
                } else {
                    ("空槽", TEXT_DIM)
                })
            } else {
                None
            };
            if let Some((state, color)) = state {
                text_in_rect(
                    hdc,
                    RECT {
                        left: left + 16,
                        top: top + 64,
                        right: left + width - 12,
                        bottom: top + 87,
                    },
                    state,
                    detail_font,
                    color,
                    false,
                );
            }
        }
        let info = RECT {
            left: 24,
            top: 330,
            right: 936,
            bottom: 368,
        };
        round_rect_colored(hdc, info, 12, SURFACE, BORDER, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: 40,
                top: 344,
                right: 50,
                bottom: 354,
            },
            GOLD,
        );
        let description = shorten(&photos::describe(), 58);
        text_in_rect(
            hdc,
            RECT {
                left: 62,
                top: 330,
                right: 920,
                bottom: 368,
            },
            &description,
            small_font,
            TEXT,
            false,
        );
        if let Some(i) = focus {
            for (n, label) in PHOTO_BUTTONS.iter().enumerate() {
                let left = 24 + 180 * n as i32;
                let enabled = match n {
                    0..=2 => true,
                    3 | 4 => photos::get(i).is_some(),
                    _ => false,
                };
                let (hover, press) = interaction_levels(photo_motion(n));
                let mut fill = if enabled {
                    mix_color(SURFACE_BUTTON, SURFACE_BUTTON_HOVER, hover)
                } else {
                    SURFACE
                };
                fill = mix_color(fill, INK_PRESSED, press / 5);
                round_rect_colored(
                    hdc,
                    RECT {
                        left,
                        top: 376,
                        right: left + 172,
                        bottom: 420,
                    },
                    13,
                    fill,
                    if enabled {
                        mix_color(BORDER, GOLD, hover / 2)
                    } else {
                        BORDER
                    },
                    1,
                );
                text_in_rect(
                    hdc,
                    RECT {
                        left,
                        top: 376,
                        right: left + 172,
                        bottom: 420,
                    },
                    label,
                    body_font,
                    if enabled {
                        mix_color(TEXT_MUTED, TEXT, hover)
                    } else {
                        TEXT_DIM
                    },
                    true,
                );
            }
        } else {
            round_rect_colored(
                hdc,
                RECT {
                    left: 24,
                    top: 376,
                    right: 936,
                    bottom: 420,
                },
                13,
                SURFACE,
                BORDER,
                1,
            );
            text_in_rect(
                hdc,
                RECT {
                    left: 44,
                    top: 376,
                    right: 916,
                    bottom: 420,
                },
                "选择自定义槽 → 查找附近女性 → 保存",
                small_font,
                TEXT_MUTED,
                false,
            );
        }

        let close = RECT {
            left: 730,
            top: 440,
            right: 940,
            bottom: 440 + ACTION_H,
        };
        let (close_hover, close_press) = interaction_levels(card_motion(PanelAction::Close));
        let close_fill = mix_color(
            mix_color(SURFACE_BUTTON, SURFACE_BUTTON_HOVER, close_hover),
            INK_PRESSED,
            close_press / 5,
        );
        round_rect_colored(
            hdc,
            close,
            16,
            close_fill,
            mix_color(BORDER, GOLD, close_hover / 2),
            1,
        );
        text_in_rect(hdc, close, "关闭面板", body_font, TEXT, true);

        let status = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let footer = if status.is_empty() {
            "单击选中 · 双击应用"
        } else {
            &status
        };
        let status_rect = RECT {
            left: 24,
            top: 500,
            right: 936,
            bottom: 532,
        };
        round_rect_colored(hdc, status_rect, 12, SURFACE, BORDER, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: 40,
                top: 511,
                right: 50,
                bottom: 521,
            },
            GOLD,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 62,
                top: 500,
                right: 920,
                bottom: 532,
            },
            footer,
            detail_font,
            TEXT_MUTED,
            false,
        );
    }
}

unsafe fn paint(hwnd: HWND) {
    if !OPEN.load(Relaxed) {
        unsafe { paint_hint(hwnd) };
        return;
    }
    let (frame, hdc) = unsafe { BufferedPaint::begin(hwnd, WIDTH, HEIGHT) };
    unsafe {
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        SetBkMode(hdc, TRANSPARENT as i32);

        fill_vertical_gradient(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: WIDTH,
                bottom: HEIGHT,
            },
            BG_TOP,
            BG_BOTTOM,
        );
        ellipse_colored(
            hdc,
            RECT {
                left: -180,
                top: -170,
                right: 330,
                bottom: 340,
            },
            rgb(31, 25, 40),
        );
        ellipse_colored(
            hdc,
            RECT {
                left: 620,
                top: -230,
                right: 1140,
                bottom: 290,
            },
            rgb(28, 23, 38),
        );
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: WIDTH,
                bottom: 128,
            },
            HEADER_TOP,
            HEADER_BOTTOM,
        );
        round_rect_colored(
            hdc,
            RECT {
                left: 24,
                top: 0,
                right: WIDTH - 24,
                bottom: 2,
            },
            1,
            GOLD_DIM,
            NO_BORDER,
            1,
        );

        let title_font = make_font(29, FW_SEMIBOLD);
        let body_font = make_font(19, FW_NORMAL);
        let small_font = make_font(16, FW_NORMAL);
        let detail_font = make_font(14, FW_NORMAL);
        let tiny_font = make_font(12, FW_NORMAL);

        paint_tabs(hdc, body_font, TEXT, TEXT_MUTED);
        if panel_tab() == PanelTab::Protagonist {
            paint_protagonist_page(
                hdc,
                title_font,
                body_font,
                small_font,
                detail_font,
                TEXT,
                TEXT_MUTED,
                SUCCESS,
            );
            DeleteObject(title_font);
            DeleteObject(body_font);
            DeleteObject(small_font);
            DeleteObject(detail_font);
            DeleteObject(tiny_font);
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_brush);
            frame.finish();
            return;
        }

        let emblem = RECT {
            left: 34,
            top: 18,
            right: 70,
            bottom: 50,
        };
        round_rect_colored(hdc, emblem, 10, SURFACE_SELECTED, GOLD, 2);
        text_in_rect(hdc, emblem, "M", title_font, GOLD_BRIGHT, true);
        text_in_rect(
            hdc,
            RECT {
                left: 82,
                top: 16,
                right: 650,
                bottom: 52,
            },
            "MANDY · 高定衣橱",
            title_font,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 680,
                top: 22,
                right: 936,
                bottom: 48,
            },
            &format!("原版 9  ·  精选 {}", roster::GUEST_OUTFITS.len()),
            detail_font,
            TEXT_MUTED,
            true,
        );

        let applied_slot = settings::wardrobe_slot();
        let selected_slot = selected_slot();
        let current = if crate::wears::naked_on() {
            "裸装开启".to_string()
        } else if settings::native_preset() {
            format!("原版套装 {}/9", settings::look(0) + 1)
        } else if settings::wardrobe_preset() {
            format!("使用 {}", shorten(&settings::slot_label(applied_slot), 12))
        } else {
            "玩家原装".to_string()
        };
        let current_pill = RECT {
            left: 34,
            top: 98,
            right: 926,
            bottom: 128,
        };
        round_rect_colored(hdc, current_pill, 13, SURFACE_ACTIVE, BORDER, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: 48,
                top: 108,
                right: 58,
                bottom: 118,
            },
            SUCCESS,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 70,
                top: 98,
                right: 650,
                bottom: 128,
            },
            &format!("当前 · {current}"),
            detail_font,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 650,
                top: 98,
                right: 916,
                bottom: 128,
            },
            &format!("已选 · {}", shorten(&entry_label(selected_slot), 13)),
            detail_font,
            GOLD_BRIGHT,
            true,
        );

        let pulse = selection_pulse();
        let first = page() * PAGE_SLOTS;
        let end = (first + PAGE_SLOTS).min(PANEL_SLOTS);
        for slot in first..end {
            let visible = slot - first;
            let col = (visible % SLOT_COLS) as i32;
            let row = (visible / SLOT_COLS) as i32;
            let left = SLOT_X + col * (SLOT_W + SLOT_GAP_X);
            let top = SLOT_Y + row * (SLOT_H + SLOT_GAP_Y);
            let selected = slot == selected_slot;
            let owned = slot_resources_loaded(slot);
            let (hover, press) = interaction_levels(slot_motion(slot));
            let mut fill = if selected {
                mix_color(SURFACE_SELECTED, SURFACE_PRIMARY_HOVER, hover.min(120) / 3)
            } else {
                mix_color(SURFACE, SURFACE_HOVER, hover)
            };
            fill = mix_color(fill, INK_PRESSED, press / 5);
            let border = if selected {
                mix_color(GOLD, GOLD_BRIGHT, pulse.max(hover / 2))
            } else {
                mix_color(BORDER, BORDER_HOVER, hover)
            };
            let rect = RECT {
                left,
                top,
                right: left + SLOT_W,
                bottom: top + SLOT_H,
            };
            round_rect_colored(
                hdc,
                rect,
                12,
                fill,
                border,
                if selected || hover > 96 { 2 } else { 1 },
            );
            if selected {
                round_rect_colored(
                    hdc,
                    RECT {
                        left: left + 7,
                        top: top + 11,
                        right: left + 10,
                        bottom: top + SLOT_H - 11,
                    },
                    2,
                    GOLD_BRIGHT,
                    NO_BORDER,
                    1,
                );
            }
            let (source, description) = if settings::is_native_slot(slot) {
                (
                    "Mandy 原版".to_string(),
                    format!("套装 {}/{}", slot + 1, settings::NATIVE_PRESET_SLOTS),
                )
            } else {
                guest_outfit(slot).map_or_else(
                    || ("未知来源".to_string(), "无效服装".to_string()),
                    |outfit| (outfit.category.to_string(), outfit.label.to_string()),
                )
            };
            let source = shorten(&source, 10);
            let description = shorten(&description, 15);
            let (state, state_color, state_bg) = if owned {
                ("已拥有", SUCCESS, SUCCESS_BG)
            } else {
                ("未拥有", WARNING, WARNING_BG)
            };
            text_in_rect(
                hdc,
                RECT {
                    left: left + 16,
                    top: top + 4,
                    right: left + SLOT_W - 86,
                    bottom: top + 22,
                },
                &source,
                detail_font,
                if selected { GOLD_BRIGHT } else { GOLD_DIM },
                false,
            );
            text_in_rect(
                hdc,
                RECT {
                    left: left + 16,
                    top: top + 23,
                    right: left + SLOT_W - 86,
                    bottom: top + 49,
                },
                &description,
                small_font,
                TEXT,
                false,
            );
            let state_rect = RECT {
                left: left + SLOT_W - 78,
                top: top + 15,
                right: left + SLOT_W - 12,
                bottom: top + 38,
            };
            round_rect_colored(hdc, state_rect, 11, state_bg, state_color, 1);
            text_in_rect(hdc, state_rect, state, tiny_font, state_color, true);
        }

        for (left, width, label, target) in [
            (40, 96, "上一页", page().saturating_sub(1)),
            (824, 96, "下一页", (page() + 1).min(PAGES - 1)),
        ] {
            let (hover, press) = interaction_levels(page_motion(target));
            let fill = mix_color(
                mix_color(SURFACE_BUTTON, SURFACE_BUTTON_HOVER, hover),
                INK_PRESSED,
                press / 5,
            );
            let rect = RECT {
                left,
                top: PAGE_NAV_Y,
                right: left + width,
                bottom: PAGE_NAV_Y + PAGE_NAV_H,
            };
            round_rect_colored(hdc, rect, 13, fill, mix_color(BORDER, GOLD, hover / 2), 1);
            text_in_rect(hdc, rect, label, detail_font, TEXT, true);
        }
        let page_badge = RECT {
            left: 402,
            top: PAGE_NAV_Y + 1,
            right: 558,
            bottom: PAGE_NAV_Y + PAGE_NAV_H - 1,
        };
        round_rect_colored(hdc, page_badge, 12, SURFACE, BORDER, 1);
        text_in_rect(
            hdc,
            page_badge,
            &format!("{} / {}", page() + 1, PAGES),
            detail_font,
            GOLD_BRIGHT,
            true,
        );

        for (left, width, label, action, primary, danger) in [
            (24, 172, "立即穿戴", PanelAction::Apply, true, false),
            (204, 172, "裸装", PanelAction::Naked, false, true),
            (384, 172, "恢复默认", PanelAction::Restore, false, false),
            (564, 172, "设为默认", PanelAction::SetDefault, false, false),
            (744, 172, "关闭面板", PanelAction::Close, false, false),
        ] {
            let (hover, press) = interaction_levels(action_motion(action));
            let base = if primary {
                SURFACE_PRIMARY
            } else if danger {
                SURFACE_DANGER
            } else {
                SURFACE_BUTTON
            };
            let hover_fill = if primary {
                SURFACE_PRIMARY_HOVER
            } else if danger {
                SURFACE_DANGER_HOVER
            } else {
                SURFACE_BUTTON_HOVER
            };
            let fill = mix_color(mix_color(base, hover_fill, hover), INK_PRESSED, press / 5);
            let rect = RECT {
                left,
                top: ACTION_ROW_Y,
                right: left + width,
                bottom: ACTION_ROW_Y + ACTION_H,
            };
            let border = if primary {
                mix_color(GOLD, GOLD_BRIGHT, hover)
            } else if danger {
                mix_color(ROSE, GOLD_BRIGHT, hover / 2)
            } else {
                mix_color(BORDER, GOLD, hover / 2)
            };
            round_rect_colored(hdc, rect, 15, fill, border, if primary { 2 } else { 1 });
            text_in_rect(hdc, rect, label, small_font, TEXT, true);
        }

        let status = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let footer = if status.is_empty() {
            "单击选中 · 双击穿戴 · 模型保留原版发型与妆容"
        } else {
            &status
        };
        let status_rect = RECT {
            left: 24,
            top: 504,
            right: 928,
            bottom: 532,
        };
        round_rect_colored(hdc, status_rect, 12, SURFACE, BORDER, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: 40,
                top: 515,
                right: 50,
                bottom: 525,
            },
            GOLD,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 62,
                top: 504,
                right: 916,
                bottom: 532,
            },
            footer,
            detail_font,
            TEXT_MUTED,
            false,
        );

        DeleteObject(title_font);
        DeleteObject(body_font);
        DeleteObject(small_font);
        DeleteObject(detail_font);
        DeleteObject(tiny_font);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
    }
    unsafe { frame.finish() };
}

unsafe fn paint_hint(hwnd: HWND) {
    let (frame, hdc) = unsafe { BufferedPaint::begin(hwnd, HINT_WIDTH, HINT_HEIGHT) };
    let title_font = unsafe { make_font(18, FW_SEMIBOLD) };
    let detail_font = unsafe { make_font(14, FW_NORMAL) };
    let status = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let detail = if status.is_empty() {
        "套装换装 · 模型切换"
    } else {
        &status
    };
    unsafe {
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        let rect = RECT {
            left: 0,
            top: 0,
            right: HINT_WIDTH,
            bottom: HINT_HEIGHT,
        };
        round_rect_colored(hdc, rect, 14, rgb(29, 24, 37), GOLD_DIM, 2);
        round_rect_colored(
            hdc,
            RECT {
                left: 8,
                top: 12,
                right: 13,
                bottom: HINT_HEIGHT - 12,
            },
            2,
            GOLD_BRIGHT,
            NO_BORDER,
            1,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 24,
                top: 3,
                right: 250,
                bottom: 27,
            },
            "MANDY · 高定衣橱",
            title_font,
            GOLD_BRIGHT,
            false,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 244,
                top: 3,
                right: HINT_WIDTH - 18,
                bottom: 27,
            },
            "按 = 打开",
            detail_font,
            TEXT,
            true,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 24,
                top: 28,
                right: HINT_WIDTH - 18,
                bottom: HINT_HEIGHT - 1,
            },
            detail,
            detail_font,
            TEXT_MUTED,
            false,
        );
        DeleteObject(title_font);
        DeleteObject(detail_font);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
    }
    unsafe { frame.finish() };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogue_slot_is_clickable_on_its_page() {
        assert_eq!(
            PANEL_SLOTS,
            crate::settings::NATIVE_PRESET_SLOTS + crate::roster::GUEST_OUTFITS.len()
        );
        assert_eq!(PAGES, PANEL_SLOTS.div_ceil(PAGE_SLOTS));
        for page_index in 0..PAGES {
            show_page(page_index);
            let first = page_index * PAGE_SLOTS;
            let end = (first + PAGE_SLOTS).min(PANEL_SLOTS);
            for slot in first..end {
                let visible = slot - first;
                let col = (visible % SLOT_COLS) as i32;
                let row = (visible / SLOT_COLS) as i32;
                let x = SLOT_X + col * (SLOT_W + SLOT_GAP_X) + 1;
                let y = SLOT_Y + row * (SLOT_H + SLOT_GAP_Y) + 1;
                assert_eq!(slot_at(x, y), Some(slot));
            }
        }
        show_page(2);
        assert_eq!(page_at(41, PAGE_NAV_Y + 1), Some(1));
        assert_eq!(page_at(825, PAGE_NAV_Y + 1), Some(3));
        assert_eq!(page_at(500, PAGE_NAV_Y + 1), None);
    }

    #[test]
    fn a_previously_applied_guest_outfit_is_the_preferred_open_position() {
        let guest = settings::NATIVE_PRESET_SLOTS + 149;
        assert_eq!(preferred_open_slot(guest as isize, 0), guest);
        assert_eq!(
            preferred_open_slot(settings::NATIVE_PRESET_SLOTS as isize - 1, 4),
            4
        );
        assert_eq!(preferred_open_slot(-1, 7), 7);
        assert_eq!(preferred_open_slot(PANEL_SLOTS as isize, 2), 2);
    }

    #[test]
    fn every_visible_action_has_a_distinct_hit_rectangle() {
        let points = [
            (25, ACTION_ROW_Y + 1, Some(PanelAction::Apply)),
            (205, ACTION_ROW_Y + 1, Some(PanelAction::Naked)),
            (385, ACTION_ROW_Y + 1, Some(PanelAction::Restore)),
            (565, ACTION_ROW_Y + 1, Some(PanelAction::SetDefault)),
            (745, ACTION_ROW_Y + 1, Some(PanelAction::Close)),
        ];
        for (x, y, expected) in points {
            assert_eq!(action_at(x, y), expected);
        }
    }

    #[test]
    fn only_wardrobe_and_protagonist_tabs_are_visible() {
        assert_eq!(tab_at(181, TAB_Y + 1), Some(PanelTab::Wardrobe));
        assert_eq!(tab_at(501, TAB_Y + 1), Some(PanelTab::Protagonist));
        assert_eq!(tab_at(481, TAB_Y + 1), None);
        assert_eq!(tab_at(781, TAB_Y + 1), None);
        assert_eq!(tab_at(500, 308), None);
    }

    #[test]
    fn all_protagonist_cards_have_non_overlapping_paged_hit_rectangles() {
        assert_eq!(PROTAGONIST_CARDS.len(), 4 + photos::SLOTS.len());
        assert_eq!(PROTAGONIST_PAGES, 1);
        let mut character_ids = std::collections::HashSet::new();
        for page in 0..PROTAGONIST_PAGES {
            let mut hit_points = std::collections::HashSet::new();
            for (index, &(action, ..)) in protagonist_cards_on_page(page).iter().enumerate() {
                let (left, top, width, height) = protagonist_card_rect(index);
                let point = (left + 1, top + 1);
                assert!(hit_points.insert(point));
                assert_eq!(
                    protagonist_control_at_page(point.0, point.1, page),
                    Some(action)
                );
                assert_eq!(PanelAction::from_code(action.code()), Some(action));
                let id = action
                    .character_id()
                    .expect("every card selects a character");
                assert!(character_ids.insert(id));
                assert!(action.character_name().is_some());
                assert_eq!(
                    protagonist_control_at_page(left + width, top, page),
                    None,
                    "the right edge belongs to the next card or the panel gap"
                );
                assert_eq!(
                    protagonist_control_at_page(left, top + height, page),
                    None,
                    "the bottom edge belongs to the next row or footer"
                );
            }
        }
        assert_eq!(
            protagonist_control_at_page(731, 441, 0),
            Some(PanelAction::Close)
        );
        assert_eq!(protagonist_control_at_page(215, 130, 0), None);
        assert_eq!(protagonist_nav_at_page(41, 441, 0), None);
        assert_eq!(
            protagonist_control_at_page(769, 125, 0),
            Some(PanelAction::SelectPhoto(0))
        );
        for i in 0..photos::SLOTS.len() {
            for action in [
                PanelAction::SearchPhoto(i),
                PanelAction::ConfirmPhoto(i),
                PanelAction::DeletePhoto(i),
            ] {
                assert_eq!(PanelAction::from_code(action.code()), Some(action));
            }
        }
        for n in 0..5 {
            assert_eq!(photo_button(25 + n * 180, 385), Some(n as usize));
        }
    }

    #[test]
    fn complete_outfit_is_the_only_visible_application_mode() {
        assert_eq!(selected_part(), ClothingPart::Whole);
    }

    #[test]
    fn dynamically_acquired_outfit_notifies_once_and_becomes_obtained() {
        let slot = settings::NATIVE_PRESET_SLOTS + roster::GUEST_OUTFITS.len() - 1;
        assert!(mark_guest_loaded(slot));
        assert!(!mark_guest_loaded(slot));
        assert!(guest_session_loaded(slot));
        assert!(slot_resources_loaded(slot));
    }

    #[test]
    fn luxury_palette_blends_without_overshooting() {
        assert_eq!(mix_color(TEXT, GOLD, 0), TEXT);
        assert_eq!(mix_color(TEXT, GOLD, 255), GOLD);
        let middle = mix_color(BG_TOP, BG_BOTTOM, 128);
        assert_ne!(middle, BG_TOP);
        assert_ne!(middle, BG_BOTTOM);
        let vertex = gradient_vertex(4, 5, rgb(0x12, 0x34, 0x56));
        assert_eq!((vertex.x, vertex.y), (4, 5));
        assert_eq!(vertex.Red, 0x1212);
        assert_eq!(vertex.Green, 0x3434);
        assert_eq!(vertex.Blue, 0x5656);
    }

    #[test]
    fn concise_labels_keep_unicode_boundaries() {
        assert_eq!(shorten("已拥有", 8), "已拥有");
        assert_eq!(shorten("这是一段非常长的服装说明", 6), "这是一段非…");
        assert_eq!(shorten("", 4), "");
        let ids = [
            tab_motion(PanelTab::Wardrobe),
            tab_motion(PanelTab::Protagonist),
            page_motion(1),
            slot_motion(0),
            action_motion(PanelAction::Apply),
            card_motion(PanelAction::Apply),
            photo_motion(0),
        ];
        assert_eq!(
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
            ids.len()
        );
    }

    #[test]
    fn panel_reveals_at_full_opacity() {
        assert_eq!(PANEL_OPEN_ALPHA, u8::MAX);
    }

    #[test]
    fn open_panel_accepts_close_hotkey_even_without_foreground() {
        assert!(should_toggle_panel_from_poll(true, false, true, false));
        assert!(!should_toggle_panel_from_poll(true, false, true, true));
        assert!(!should_toggle_panel_from_poll(false, false, true, false));
        assert!(should_toggle_panel_from_poll(false, true, true, false));
    }

    #[test]
    fn modal_input_guard_only_blocks_while_the_panel_is_open() {
        assert!(should_block_panel_input(true, true));
        assert!(!should_block_panel_input(false, true));
        assert!(!should_block_panel_input(false, false));
        assert!(!should_block_panel_input(true, false));
    }

    #[test]
    fn prefetch_hover_waits_only_for_the_short_stability_window() {
        let start = Instant::now();
        assert!(!hover_prefetch_ready(
            start,
            start + HOVER_PREFETCH_DELAY - Duration::from_millis(1)
        ));
        assert!(hover_prefetch_ready(start, start + HOVER_PREFETCH_DELAY));
        assert_eq!(slot_motion(149), SLOT_MOTION_BASE + 149);
        assert_eq!(
            card_motion(PanelAction::SelectVicki),
            CARD_MOTION_BASE + PanelAction::SelectVicki.code()
        );
    }

    #[test]
    fn panel_mouse_events_use_private_double_click_detection() {
        let first_down = Instant::now();
        let first = PanelClick {
            down_at: first_down,
            x: 120,
            y: 180,
            target: 42,
        };
        let second = PanelClick {
            down_at: first_down + Duration::from_millis(220),
            x: 123,
            y: 182,
            target: 42,
        };
        assert!(panel_double_click(
            Some(first),
            second,
            Duration::from_millis(500),
            8,
            8
        ));
        assert!(!panel_double_click(
            Some(first),
            PanelClick {
                target: 43,
                ..second
            },
            Duration::from_millis(500),
            8,
            8
        ));
        assert!(!panel_double_click(
            Some(first),
            PanelClick {
                down_at: first_down + Duration::from_millis(700),
                ..second
            },
            Duration::from_millis(500),
            8,
            8
        ));
        assert!(!panel_double_click(
            Some(first),
            PanelClick { x: 140, ..second },
            Duration::from_millis(500),
            8,
            8
        ));
    }
}
