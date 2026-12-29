//! The modal modern preset panel drawn above the game. While open, private low-level mouse and
//! keyboard guards plus the Luau companion suspend player controls so mouse movement/left click
//! can never rotate the camera or trigger gameplay. The OPEN flag is cleared first when the panel
//! closes, so hook callbacks pass input through immediately while the hooks themselves are
//! uninstalled and the game-side control lock is released.

use std::collections::VecDeque;
use std::sync::atomic::{
    AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed,
};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, DeleteDC, DeleteObject, DrawTextW, EndPaint, GdiGradientFill,
    GetStockObject, InvalidateRect, LineTo, MoveToEx, Polygon, RoundRect, ScreenToClient,
    SelectObject, SetBkMode, SetDCBrushColor, SetDCPenColor, SetTextColor, SetWindowRgn,
    UpdateWindow, CLEARTYPE_QUALITY, DC_BRUSH, DC_PEN, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    FW_SEMIBOLD, GRADIENT_FILL_RECT_V, GRADIENT_RECT, HBITMAP, HDC, HFONT, HGDIOBJ, NULL_BRUSH,
    PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT, TRIVERTEX,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetDoubleClickTime, ReleaseCapture, SetCapture, VK_ESCAPE, VK_OEM_MINUS,
    VK_OEM_PLUS, VK_SUBTRACT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowThreadProcessId, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
    RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, CS_DBLCLKS,
    CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, LWA_ALPHA,
    LWA_COLORKEY, MSG, MSLLHOOKSTRUCT, SM_CXDOUBLECLK, SM_CXDRAG, SM_CXSCREEN, SM_CYDOUBLECLK,
    SM_CYDRAG, SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOREDRAW, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_ACTIVATEAPP,
    WM_CANCELMODE, WM_CAPTURECHANGED, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_SYSKEYUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::{photos, roster, settings};

const WIDTH: i32 = 960;
const HEIGHT: i32 = 550;
const COMPACT_WIDTH: i32 = 430;
const COMPACT_HEIGHT: i32 = 676;
const WHEEL_WIDTH: i32 = 1600;
const WHEEL_HEIGHT: i32 = 900;
const WHEEL_VISIBLE_ITEMS: usize = 8;
const WHEEL_GAP_DEGREES: f32 = 11.0;
const WHEEL_HUB_GAP: i32 = 38;
const WHEEL_HINT_W: i32 = 430;
const WHEEL_HINT_H: i32 = 104;
const WHEEL_HINT_MARGIN: i32 = 26;
const WHEEL_WINDOW_ALPHA: u8 = 205;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WheelLayout {
    width: i32,
    height: i32,
    center_x: i32,
    center_y: i32,
    hub_radius: i32,
    ring_inner_radius: i32,
    ring_outer_radius: i32,
}

fn wheel_layout_for(width: i32, height: i32) -> WheelLayout {
    let width = width.max(640);
    let height = height.max(480);
    let short = width.min(height);
    let ring_outer_radius = ((short as f32 * 0.46).floor() as i32).max(220);
    let ring_inner_radius = ((ring_outer_radius as f32 * 0.58).round() as i32).max(132);
    let hub_radius = (ring_inner_radius - WHEEL_HUB_GAP).max(96);
    WheelLayout {
        width,
        height,
        center_x: width / 2,
        center_y: height / 2,
        hub_radius,
        ring_inner_radius,
        ring_outer_radius,
    }
}

fn wheel_screen_dimensions() -> (i32, i32) {
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if width >= 640 && height >= 480 {
        (width, height)
    } else {
        (WHEEL_WIDTH, WHEEL_HEIGHT)
    }
}

fn current_wheel_layout() -> WheelLayout {
    let (width, height) = wheel_screen_dimensions();
    wheel_layout_for(width, height)
}
const COMPACT_PANEL_MARGIN: i32 = 20;
const COMPACT_TAB_Y: i32 = 50;
const COMPACT_TAB_W: i32 = 64;
const COMPACT_TAB_GAP: i32 = 4;
const COMPACT_TAB_H: i32 = 28;
const COMPACT_LIST_X: i32 = 14;
const COMPACT_LIST_Y: i32 = 118;
const COMPACT_LIST_W: i32 = 394;
const COMPACT_ROW_H: i32 = 36;
const COMPACT_ROW_GAP: i32 = 4;
const COMPACT_VISIBLE_ROWS: usize = 10;
const COMPACT_CONTEXT_Y: i32 = 88;
const COMPACT_FOOTER_Y: i32 = 530;
const COMPACT_LIST_PANEL_X: i32 = 10;
const COMPACT_LIST_PANEL_Y: i32 = 114;
const COMPACT_LIST_PANEL_W: i32 = 414;
const COMPACT_LIST_PANEL_H: i32 = 404;
const COMPACT_FOOTER_PANEL_X: i32 = 10;
const COMPACT_FOOTER_PANEL_Y: i32 = 522;
const COMPACT_FOOTER_PANEL_W: i32 = 414;
const COMPACT_FOOTER_PANEL_H: i32 = 142;
const HINT_WIDTH: i32 = 620;
const HINT_HEIGHT: i32 = 54;
const CONTENT_X: i32 = 200;
const CONTENT_RIGHT: i32 = 936;
const SLOT_X: i32 = CONTENT_X;
const SLOT_Y: i32 = 140;
const SLOT_W: i32 = 232;
const SLOT_H: i32 = 52;
const SLOT_GAP_X: i32 = 16;
const SLOT_GAP_Y: i32 = 8;
const SLOT_COLS: usize = 3;
const PAGE_SLOTS: usize = 12;
pub(crate) const PANEL_SLOTS: usize = settings::NATIVE_PRESET_SLOTS + roster::GUEST_OUTFITS.len();
#[cfg(test)]
const PAGES: usize = PANEL_SLOTS.div_ceil(PAGE_SLOTS);
const LOADED_GUEST_WORDS: usize = roster::GUEST_OUTFITS.len().div_ceil(64);
const PAGE_NAV_Y: i32 = 388;
const PAGE_NAV_H: i32 = 44;
const PAGE_NAV_W: i32 = 96;
const MODEL_NAV_Y: i32 = 330;
const ACTION_ROW_Y: i32 = 450;
const ACTION_H: i32 = 46;
const PROTAGONIST_CARD_X: i32 = CONTENT_X;
const PROTAGONIST_CARD_Y: i32 = 124;
const PROTAGONIST_CARD_W: i32 = 136;
const PROTAGONIST_CARD_H: i32 = 92;
const PROTAGONIST_CARD_GAP_X: i32 = 12;
const PROTAGONIST_CARD_GAP_Y: i32 = 12;
const PROTAGONIST_CARD_COLS: i32 = 5;
const PROTAGONIST_CARDS_PER_PAGE: usize = 10;
const PROTAGONIST_PAGES: usize = PROTAGONIST_CARDS.len().div_ceil(PROTAGONIST_CARDS_PER_PAGE);
const MODEL_ACTION_Y: i32 = 440;
const MODEL_APPLY_LEFT: i32 = 596;
const MODEL_APPLY_RIGHT: i32 = 800;
const MODEL_APPLY_MOTION: isize = 5000;
const TAB_X: i32 = 36;
const TAB_Y: i32 = 110;
const TAB_W: i32 = 128;
const TAB_H: i32 = 30;
const TAB_STEP: i32 = 33;
const MIX_PART_Y: i32 = 82;
const MIX_PART_W: i32 = 96;
const MIX_PART_H: i32 = 36;
const MIX_PART_STEP: i32 = 104;
const WHEEL_DELTA: i32 = 120;
const PHOTO_BUTTON_Y: i32 = 382;
const PHOTO_BUTTON_W: i32 = 136;
const PHOTO_BUTTON_STEP: i32 = 148;
const SELECT_PHOTO_BASE: isize = 100;
const SEARCH_PHOTO_BASE: isize = 140;
const CONFIRM_PHOTO_BASE: isize = 180;
const DELETE_PHOTO_BASE: isize = 220;
const PANEL_TIMER_ID: usize = 0x4d;
const PANEL_POLL_MS: u32 = 25;
const TOAST_WIDTH: i32 = 520;
const TOAST_HEIGHT: i32 = 72;
const TOAST_TIMER_ID: usize = 0x4e;
const TOAST_LIFETIME: Duration = Duration::from_secs(3);
const PHOTO_CONFIRM_WINDOW: Duration = Duration::from_secs(8);
const PROGRESS_WIDTH: i32 = 640;
const PROGRESS_HEIGHT: i32 = 72;
const PROGRESS_TOP: i32 = 26;
const PROGRESS_TIMER_ID: usize = 0x51;
const PROGRESS_IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const PROGRESS_DONE_HOLD: Duration = Duration::from_millis(450);
const PANEL_OPEN_ALPHA: u8 = 255;
const LANGUAGE_BUTTON_MOTION: isize = 6000;
const SELECTION_PULSE: Duration = Duration::from_millis(260);
const SCREEN_TRANSITION: Duration = Duration::from_millis(190);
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
const WM_APP_PANEL_NAV: u32 = 0x8000 + 0x51;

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
const SURFACE_PRIMARY_HOVER: u32 = rgb(138, 96, 59);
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

// Compact panel visual tokens. The opaque panel, warm gold focus ring and neutral row surfaces
// deliberately separate navigation, content and status layers instead of repeating purple strips.
const COMPACT_BG_TOP: u32 = rgb(15, 17, 23);
const COMPACT_BG_BOTTOM: u32 = rgb(8, 10, 14);
const COMPACT_HEADER_TOP: u32 = rgb(29, 26, 25);
const COMPACT_HEADER_BOTTOM: u32 = rgb(18, 19, 24);
const COMPACT_OUTER_BORDER: u32 = rgb(176, 143, 94);
const COMPACT_INNER_BORDER: u32 = rgb(48, 45, 43);
const COMPACT_NAV_BG: u32 = rgb(16, 19, 26);
const COMPACT_NAV_HOVER: u32 = rgb(28, 31, 40);
const COMPACT_NAV_SELECTED: u32 = rgb(62, 46, 29);
const COMPACT_LIST_BG: u32 = rgb(10, 13, 18);
const COMPACT_LIST_BORDER: u32 = rgb(39, 42, 51);
const COMPACT_ROW_HOVER: u32 = rgb(26, 29, 37);
const COMPACT_ROW_HOVER_BORDER: u32 = rgb(86, 75, 61);
const COMPACT_ROW_SELECTED: u32 = rgb(57, 43, 28);
const COMPACT_ROW_SELECTED_HOVER: u32 = rgb(70, 52, 32);
const COMPACT_ICON_BG: u32 = rgb(22, 25, 33);
const COMPACT_ICON_HOVER: u32 = rgb(34, 36, 44);
const COMPACT_DIVIDER: u32 = rgb(31, 34, 43);
const COMPACT_FOOTER_BG: u32 = rgb(15, 18, 25);
const COMPACT_FOOTER_BORDER: u32 = rgb(43, 45, 53);
const COMPACT_KEY_BG: u32 = rgb(26, 29, 38);
const COMPACT_KEY_BORDER: u32 = rgb(126, 105, 78);

// Frosted-glass wheel: cool translucent layers stay visually quiet, while the single item
// selected in the right-hand list owns the warm focus accent.
const WHEEL_GLASS_RING: u32 = rgb(27, 37, 51);
const WHEEL_GLASS_RING_ALT: u32 = rgb(20, 29, 42);
const WHEEL_GLASS_RING_HOVER: u32 = rgb(43, 57, 74);
const WHEEL_GLASS_RING_ACTIVE: u32 = rgb(59, 76, 96);
const WHEEL_GLASS_BORDER: u32 = rgb(108, 128, 148);
const WHEEL_GLASS_BORDER_ACTIVE: u32 = rgb(176, 196, 215);
const WHEEL_GLASS_HUB: u32 = rgb(20, 29, 41);
const WHEEL_GLASS_PANEL: u32 = rgb(18, 26, 38);
const WHEEL_GLASS_HIGHLIGHT: u32 = rgb(174, 192, 209);
const WHEEL_KEY_COLOR: u32 = rgb(255, 0, 255);
static OPEN: AtomicBool = AtomicBool::new(false);
static HWND_VALUE: AtomicIsize = AtomicIsize::new(0);
static MOUSE_HOOK: AtomicIsize = AtomicIsize::new(0);
static KEYBOARD_HOOK: AtomicIsize = AtomicIsize::new(0);
static HOOK_OWNER_THREAD: AtomicU32 = AtomicU32::new(0);
static HOOK_SYNC_DONE: AtomicBool = AtomicBool::new(false);
static HOOK_FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);
static TOAST_HWND: AtomicIsize = AtomicIsize::new(0);
static PROGRESS_HWND: AtomicIsize = AtomicIsize::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
static START_RETRY_AFTER: Mutex<Option<Instant>> = Mutex::new(None);
static HOOK_SYNC_RETRY_AFTER: Mutex<Option<Instant>> = Mutex::new(None);
static STATUS: Mutex<String> = Mutex::new(String::new());
static TOAST_TEXT: Mutex<String> = Mutex::new(String::new());
static TOAST_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
static TOAST_STARTED: Mutex<Option<Instant>> = Mutex::new(None);
struct ProgressState {
    text: String,
    percent: u8,
    until: Option<Instant>,
}

static PROGRESS: Mutex<ProgressState> = Mutex::new(ProgressState {
    text: String::new(),
    percent: 0,
    until: None,
});
static SELECTION_AT: Mutex<Option<Instant>> = Mutex::new(None);
static SCREEN_TRANSITION_AT: Mutex<Option<Instant>> = Mutex::new(None);
static SELECTED_SLOT: AtomicIsize = AtomicIsize::new(0);
static SELECTED_PLAYER_OUTFIT: AtomicIsize = AtomicIsize::new(-1);
static PAGE: AtomicIsize = AtomicIsize::new(0);
static LAST_APPLIED_GUEST: AtomicIsize = AtomicIsize::new(-1);
static LOADED_GUEST: [AtomicU64; LOADED_GUEST_WORDS] =
    [const { AtomicU64::new(0) }; LOADED_GUEST_WORDS];
static ACTION: Mutex<Option<(PanelAction, usize)>> = Mutex::new(None);
static PREVIOUS_FOREGROUND: AtomicIsize = AtomicIsize::new(0);
static PANEL_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static LANGUAGE_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static FAVORITE_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static POINTER_X: AtomicIsize = AtomicIsize::new(0);
static POINTER_Y: AtomicIsize = AtomicIsize::new(0);
static POINTER_INSIDE: AtomicBool = AtomicBool::new(false);
static MOUSE_DOWN: AtomicBool = AtomicBool::new(false);
static HOVER_TARGET: AtomicIsize = AtomicIsize::new(NO_HOVER);
static HOVER_LEVEL: AtomicU8 = AtomicU8::new(0);
static PRESS_LEVEL: AtomicU8 = AtomicU8::new(0);
static HOVER_SINCE: Mutex<Option<(isize, Instant)>> = Mutex::new(None);
static PANEL_TAB: AtomicU8 = AtomicU8::new(PanelTab::Wardrobe as u8);
static WARDROBE_FILTER: AtomicU8 = AtomicU8::new(WardrobeFilter::All as u8);
static SELECTED_PART: AtomicU8 = AtomicU8::new(ClothingPart::Whole as u8);
static SELECTED_PROFILE: AtomicU8 = AtomicU8::new(0);
static PROTAGONIST_PAGE: AtomicU8 = AtomicU8::new(0);
/// Model cards are selectable like wardrobe cards. A selection only moves this highlight; only
/// a double-click (or an explicit action button) publishes `ACTION` and closes the panel.
static SELECTED_PROTAGONIST: AtomicIsize = AtomicIsize::new(0);
static WHEEL_REMAINDER: AtomicIsize = AtomicIsize::new(0);
static HOOK_LEFT_HELD: AtomicBool = AtomicBool::new(false);
static PANEL_MOUSE_EVENTS: Mutex<VecDeque<PanelMouseEvent>> = Mutex::new(VecDeque::new());
static PANEL_CLICKS: Mutex<ClickSequence> = Mutex::new(ClickSequence::new());
static CONFIG_IMPORT_ARMED: Mutex<Option<Instant>> = Mutex::new(None);
static PHOTO_OVERWRITE_ARMED: Mutex<Option<(usize, Instant)>> = Mutex::new(None);
static PHOTO_DELETE_ARMED: Mutex<Option<(usize, Instant)>> = Mutex::new(None);
static PROFILE_IMPORT_PREVIEW: Mutex<Option<(crate::profiles::ProfileRecord, u8, Instant)>> =
    Mutex::new(None);
static PHOTO_SAVE_TARGET: AtomicUsize = AtomicUsize::new(usize::MAX);
static WHEEL_ROOT: AtomicBool = AtomicBool::new(true);
static COMPACT_FOCUS: AtomicIsize = AtomicIsize::new(0);
static COMPACT_SECTION: AtomicU8 = AtomicU8::new(0);
static PANEL_NAV_EVENTS: Mutex<VecDeque<PanelNavEvent>> = Mutex::new(VecDeque::new());
static PANEL_KEY_BINDINGS: Mutex<Option<PanelKeyBindings>> = Mutex::new(None);
static GAMEPAD_NAV_MASK: AtomicU32 = AtomicU32::new(0);
static GAMEPAD_NAV_REPEAT_AT: Mutex<Option<Instant>> = Mutex::new(None);
static GAMEPAD_OPEN_CHORD_DOWN: AtomicBool = AtomicBool::new(false);
static GAMEPAD_PANEL_RELEASE_WAIT: AtomicBool = AtomicBool::new(false);
static GAMEPAD_FAMILY: AtomicU8 = AtomicU8::new(GamepadFamily::Generic as u8);

#[derive(Clone, Copy)]
struct PanelMouseEvent {
    kind: PanelMouseKind,
    x: i32,
    y: i32,
    at: Instant,
}

#[derive(Clone, Copy)]
enum PanelMouseKind {
    Down,
    Up,
    Drag,
    Cancel,
    Wheel(i32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PanelNavEvent {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Cancel,
    ToggleLanguage,
    ToggleFavorite,
}

fn is_language_hotkey(vk: u32) -> bool {
    vk == VK_OEM_MINUS as u32 || vk == VK_SUBTRACT as u32
}

fn is_favorite_hotkey(vk: u32) -> bool {
    vk == b'F' as u32
}

#[derive(Clone, Debug, Default)]
struct PanelKeyBindings {
    up: Vec<u32>,
    down: Vec<u32>,
    left: Vec<u32>,
    right: Vec<u32>,
    confirm: Vec<u32>,
    cancel: Vec<u32>,
}

impl PanelKeyBindings {
    fn event_for_key(&self, key: u32) -> Option<PanelNavEvent> {
        if self.up.contains(&key) {
            Some(PanelNavEvent::Up)
        } else if self.down.contains(&key) {
            Some(PanelNavEvent::Down)
        } else if self.left.contains(&key) {
            Some(PanelNavEvent::Left)
        } else if self.right.contains(&key) {
            Some(PanelNavEvent::Right)
        } else if self.confirm.contains(&key) {
            Some(PanelNavEvent::Confirm)
        } else if self.cancel.contains(&key) {
            Some(PanelNavEvent::Cancel)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PageDirection {
    Previous,
    Next,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum WardrobeFilter {
    All = 0,
    Favorites = 1,
    Recent = 2,
}

impl PageDirection {
    const fn step(self) -> isize {
        match self {
            Self::Previous => -1,
            Self::Next => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum CompactSection {
    WardrobeRoot = 0,
    WardrobeNative,
    WardrobeCatalog,
    WardrobeFavorites,
    WardrobeRecent,
    WardrobeActions,
    MixRoot,
    MixParts,
    MixCatalog,
    MixActions,
    ModelsRoot,
    ModelsBuiltin,
    ModelsCustom01,
    ModelsCustom11,
    ModelsCustom21,
    ModelsManage,
    ModelsMaintenance,
    OutfitsRoot,
    OutfitsSlots,
    OutfitsActions,
    ProfilesRoot,
    ProfilesList,
    ProfilesActions,
    SettingsRoot,
    ModelsSaveTarget,
}

impl CompactSection {
    const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::WardrobeNative,
            2 => Self::WardrobeCatalog,
            3 => Self::WardrobeFavorites,
            4 => Self::WardrobeRecent,
            5 => Self::WardrobeActions,
            6 => Self::MixRoot,
            7 => Self::MixParts,
            8 => Self::MixCatalog,
            9 => Self::MixActions,
            10 => Self::ModelsRoot,
            11 => Self::ModelsBuiltin,
            12 => Self::ModelsCustom01,
            13 => Self::ModelsCustom11,
            14 => Self::ModelsCustom21,
            15 => Self::ModelsManage,
            16 => Self::ModelsMaintenance,
            17 => Self::OutfitsRoot,
            18 => Self::OutfitsSlots,
            19 => Self::OutfitsActions,
            20 => Self::ProfilesRoot,
            21 => Self::ProfilesList,
            22 => Self::ProfilesActions,
            23 => Self::SettingsRoot,
            24 => Self::ModelsSaveTarget,
            _ => Self::WardrobeRoot,
        }
    }

    const fn root_for_tab(tab: PanelTab) -> Self {
        match tab {
            PanelTab::Wardrobe => Self::WardrobeRoot,
            PanelTab::Mix => Self::MixRoot,
            PanelTab::Protagonist => Self::ModelsRoot,
            PanelTab::PlayerOutfits => Self::OutfitsRoot,
            PanelTab::Profiles => Self::ProfilesRoot,
            PanelTab::Settings => Self::SettingsRoot,
        }
    }

    const fn tab(self) -> PanelTab {
        match self {
            Self::WardrobeRoot
            | Self::WardrobeNative
            | Self::WardrobeCatalog
            | Self::WardrobeFavorites
            | Self::WardrobeRecent
            | Self::WardrobeActions => PanelTab::Wardrobe,
            Self::MixRoot | Self::MixParts | Self::MixCatalog | Self::MixActions => PanelTab::Mix,
            Self::ModelsRoot
            | Self::ModelsBuiltin
            | Self::ModelsCustom01
            | Self::ModelsCustom11
            | Self::ModelsCustom21
            | Self::ModelsManage
            | Self::ModelsMaintenance
            | Self::ModelsSaveTarget => PanelTab::Protagonist,
            Self::OutfitsRoot | Self::OutfitsSlots | Self::OutfitsActions => {
                PanelTab::PlayerOutfits
            }
            Self::ProfilesRoot | Self::ProfilesList | Self::ProfilesActions => PanelTab::Profiles,
            Self::SettingsRoot => PanelTab::Settings,
        }
    }

    const fn parent(self) -> Option<Self> {
        match self {
            Self::WardrobeNative
            | Self::WardrobeCatalog
            | Self::WardrobeFavorites
            | Self::WardrobeRecent
            | Self::WardrobeActions => Some(Self::WardrobeRoot),
            Self::MixParts | Self::MixCatalog | Self::MixActions => Some(Self::MixRoot),
            Self::ModelsBuiltin
            | Self::ModelsCustom01
            | Self::ModelsCustom11
            | Self::ModelsCustom21
            | Self::ModelsManage
            | Self::ModelsMaintenance => Some(Self::ModelsRoot),
            Self::ModelsSaveTarget => Some(Self::ModelsManage),
            Self::OutfitsSlots | Self::OutfitsActions => Some(Self::OutfitsRoot),
            Self::ProfilesList | Self::ProfilesActions => Some(Self::ProfilesRoot),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PanelTarget {
    Tab(PanelTab),
    Page(PanelTab, PageDirection),
    Outfit(usize),
    PlayerOutfit(usize),
    Model(PanelAction),
    ApplyModel(PanelAction),
    WardrobeAction(PanelAction, Option<usize>),
    PhotoButton(usize, usize),
    PhotoSaveTarget(usize),
    Language,
    Filter(WardrobeFilter),
    ToggleFavorite,
    Part(ClothingPart),
    Profile(usize),
    ProfileSave,
    ProfileApply,
    ProfileExport,
    ProfileImportFile,
    ProfileCopyCode,
    ProfilePasteCode,
    ConfigExport,
    ConfigImport,
    UiStyle(bool),
    Submenu(CompactSection),
    WheelRoot,
    Back,
    Close,
}

#[derive(Clone, Debug)]
struct CompactItem {
    target: PanelTarget,
    title: String,
    detail: String,
    enabled: bool,
    active: bool,
    danger: bool,
    status_dot: Option<bool>,
}

impl CompactItem {
    fn new(target: PanelTarget, title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            target,
            title: title.into(),
            detail: detail.into(),
            enabled: true,
            active: false,
            danger: false,
            status_dot: None,
        }
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    fn status_dot(mut self, saved: bool) -> Self {
        self.status_dot = Some(saved);
        self
    }

    fn status_dot_if(self, condition: bool, saved: bool) -> Self {
        if condition {
            self.status_dot(saved)
        } else {
            self
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CompactIcon {
    Folder,
    Clothing,
    Model,
    Action,
    Back,
    Forward,
    Config,
    Tool,
    Close,
    Favorite,
    Find,
    Save,
    Delete,
    Restore,
    PageUp,
    PageDown,
}

fn compact_icon_for(target: PanelTarget) -> CompactIcon {
    match target {
        PanelTarget::Submenu(_)
        | PanelTarget::Filter(_)
        | PanelTarget::WardrobeAction(PanelAction::OpenPlayerOutfits, _)
        | PanelTarget::ProfileImportFile => CompactIcon::Folder,
        PanelTarget::Outfit(_) | PanelTarget::PlayerOutfit(_) | PanelTarget::Part(_) => {
            CompactIcon::Clothing
        }
        PanelTarget::Model(_) | PanelTarget::Profile(_) | PanelTarget::ApplyModel(_) => {
            CompactIcon::Model
        }
        PanelTarget::Page(tab, direction) => match (tab, direction) {
            (_, PageDirection::Previous) => CompactIcon::PageUp,
            (_, PageDirection::Next) => CompactIcon::PageDown,
        },
        PanelTarget::Back => CompactIcon::Back,
        PanelTarget::ConfigExport | PanelTarget::ConfigImport => CompactIcon::Config,
        PanelTarget::UiStyle(_) => CompactIcon::Config,
        PanelTarget::Close => CompactIcon::Close,
        PanelTarget::ToggleFavorite => CompactIcon::Favorite,
        PanelTarget::PhotoButton(0, _) => CompactIcon::Find,
        PanelTarget::PhotoButton(1, _) => CompactIcon::Forward,
        PanelTarget::PhotoButton(2, _) => CompactIcon::Save,
        PanelTarget::PhotoButton(3, _) => CompactIcon::Action,
        PanelTarget::PhotoButton(4, _) => CompactIcon::Delete,
        PanelTarget::PhotoSaveTarget(_) => CompactIcon::Save,
        PanelTarget::ProfileSave => CompactIcon::Save,
        PanelTarget::ProfileApply => CompactIcon::Action,
        PanelTarget::ProfileExport
        | PanelTarget::ProfileCopyCode
        | PanelTarget::ProfilePasteCode => CompactIcon::Tool,
        PanelTarget::WardrobeAction(PanelAction::RestoreOriginal, _) => CompactIcon::Restore,
        PanelTarget::WardrobeAction(PanelAction::ExportDiagnostics, _) => CompactIcon::Tool,
        _ => CompactIcon::Action,
    }
}

fn compact_tab_icon(tab: PanelTab) -> CompactIcon {
    match tab {
        PanelTab::Wardrobe => CompactIcon::Clothing,
        PanelTab::Protagonist => CompactIcon::Model,
        PanelTab::PlayerOutfits => CompactIcon::Save,
        PanelTab::Profiles => CompactIcon::Config,
        PanelTab::Mix => CompactIcon::Tool,
        PanelTab::Settings => CompactIcon::Config,
    }
}

fn compact_tab_label(tab: PanelTab) -> &'static str {
    if settings::ui_is_english() {
        match tab {
            PanelTab::Wardrobe => "Outfits",
            PanelTab::Protagonist => "Models",
            PanelTab::PlayerOutfits => "Sets",
            PanelTab::Profiles => "Profiles",
            PanelTab::Mix => "Mix",
            PanelTab::Settings => "Settings",
        }
    } else {
        match tab {
            PanelTab::Wardrobe => "服装",
            PanelTab::Protagonist => "模型",
            PanelTab::PlayerOutfits => "套装",
            PanelTab::Profiles => "档案",
            PanelTab::Mix => "混搭",
            PanelTab::Settings => "设置",
        }
    }
}

unsafe fn draw_compact_icon(hdc: HDC, bounds: RECT, icon: CompactIcon, color: u32, clear: u32) {
    let x = bounds.left;
    let y = bounds.top;
    let fill = |left: i32, top: i32, width: i32, height: i32, color: u32| unsafe {
        fill_vertical_gradient(
            hdc,
            RECT {
                left: x + left,
                top: y + top,
                right: x + left + width,
                bottom: y + top + height,
            },
            color,
            color,
        );
    };
    let polygon = |points: &mut [POINT], color: u32| unsafe {
        SetDCBrushColor(hdc, color);
        SetDCPenColor(hdc, color);
        Polygon(hdc, points.as_ptr(), points.len() as i32);
    };
    let line = |x1: i32, y1: i32, x2: i32, y2: i32, width: i32, color: u32| unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let old = SelectObject(hdc, pen);
        MoveToEx(hdc, x + x1, y + y1, std::ptr::null_mut());
        LineTo(hdc, x + x2, y + y2);
        SelectObject(hdc, old);
        DeleteObject(pen);
    };
    match icon {
        CompactIcon::Folder => {
            fill(2, 3, 7, 4, color);
            fill(1, 6, 16, 10, color);
            fill(3, 8, 12, 2, clear);
        }
        CompactIcon::Clothing => {
            let mut points = [
                POINT { x: x + 5, y: y + 2 },
                POINT { x: x + 7, y: y + 1 },
                POINT { x: x + 9, y: y + 3 },
                POINT {
                    x: x + 11,
                    y: y + 1,
                },
                POINT {
                    x: x + 13,
                    y: y + 2,
                },
                POINT {
                    x: x + 17,
                    y: y + 6,
                },
                POINT {
                    x: x + 14,
                    y: y + 9,
                },
                POINT {
                    x: x + 13,
                    y: y + 7,
                },
                POINT {
                    x: x + 13,
                    y: y + 16,
                },
                POINT {
                    x: x + 5,
                    y: y + 16,
                },
                POINT { x: x + 5, y: y + 7 },
                POINT { x: x + 4, y: y + 9 },
                POINT { x: x + 1, y: y + 6 },
            ];
            polygon(&mut points, color);
        }
        CompactIcon::Model => unsafe {
            ellipse_colored(
                hdc,
                RECT {
                    left: x + 6,
                    top: y + 1,
                    right: x + 12,
                    bottom: y + 8,
                },
                color,
            );
            round_rect_colored(
                hdc,
                RECT {
                    left: x + 3,
                    top: y + 9,
                    right: x + 15,
                    bottom: y + 17,
                },
                4,
                color,
                NO_BORDER,
                1,
            );
        },
        CompactIcon::Action => {
            let mut points = [
                POINT { x: x + 5, y: y + 3 },
                POINT {
                    x: x + 14,
                    y: y + 9,
                },
                POINT {
                    x: x + 5,
                    y: y + 15,
                },
            ];
            polygon(&mut points, color);
        }
        CompactIcon::Back | CompactIcon::PageUp => {
            line(14, 9, 4, 9, 2, color);
            line(8, 5, 4, 9, 2, color);
            line(4, 9, 8, 13, 2, color);
        }
        CompactIcon::Forward | CompactIcon::PageDown => {
            line(4, 9, 14, 9, 2, color);
            line(10, 5, 14, 9, 2, color);
            line(14, 9, 10, 13, 2, color);
        }
        CompactIcon::Config => {
            for (row, knob) in [(4, 6), (9, 12), (14, 8)] {
                line(2, row, 16, row, 1, color);
                unsafe {
                    ellipse_colored(
                        hdc,
                        RECT {
                            left: x + knob - 2,
                            top: y + row - 2,
                            right: x + knob + 3,
                            bottom: y + row + 3,
                        },
                        color,
                    );
                }
            }
        }
        CompactIcon::Tool => {
            fill(3, 2, 12, 15, color);
            fill(5, 4, 8, 2, clear);
            fill(5, 8, 8, 1, clear);
            fill(5, 11, 6, 1, clear);
        }
        CompactIcon::Close => {
            line(4, 4, 14, 14, 2, color);
            line(14, 4, 4, 14, 2, color);
        }
        CompactIcon::Favorite => {
            let mut points = [
                POINT { x: x + 9, y: y + 1 },
                POINT {
                    x: x + 16,
                    y: y + 9,
                },
                POINT {
                    x: x + 9,
                    y: y + 17,
                },
                POINT { x: x + 2, y: y + 9 },
            ];
            polygon(&mut points, color);
        }
        CompactIcon::Find => {
            unsafe {
                ellipse_colored(
                    hdc,
                    RECT {
                        left: x + 2,
                        top: y + 2,
                        right: x + 12,
                        bottom: y + 12,
                    },
                    color,
                );
                ellipse_colored(
                    hdc,
                    RECT {
                        left: x + 4,
                        top: y + 4,
                        right: x + 10,
                        bottom: y + 10,
                    },
                    clear,
                );
            }
            line(10, 10, 16, 16, 2, color);
        }
        CompactIcon::Save => {
            fill(2, 2, 14, 14, color);
            fill(5, 3, 8, 5, clear);
            fill(5, 10, 8, 4, clear);
        }
        CompactIcon::Delete => {
            fill(5, 2, 8, 2, color);
            fill(3, 5, 12, 11, color);
            fill(6, 7, 1, 7, clear);
            fill(9, 7, 1, 7, clear);
            fill(12, 7, 1, 7, clear);
        }
        CompactIcon::Restore => {
            line(15, 9, 4, 9, 2, color);
            line(8, 4, 4, 9, 2, color);
            line(4, 9, 8, 14, 2, color);
            unsafe {
                ellipse_colored(
                    hdc,
                    RECT {
                        left: x + 12,
                        top: y + 6,
                        right: x + 18,
                        bottom: y + 12,
                    },
                    color,
                );
            }
        }
    }
}

impl PanelTarget {
    fn motion(self) -> isize {
        match self {
            Self::Tab(tab) => tab_motion(tab),
            Self::Page(tab, direction) => page_motion(tab, direction),
            Self::Outfit(slot) => slot_motion(slot),
            Self::PlayerOutfit(slot) => 5100 + slot as isize,
            Self::Model(action) => card_motion(action),
            Self::ApplyModel(_) => MODEL_APPLY_MOTION,
            Self::WardrobeAction(action, _) => action_motion(action),
            Self::PhotoButton(button, _) => photo_motion(button),
            Self::PhotoSaveTarget(slot) => 7600 + slot as isize,
            Self::Language => LANGUAGE_BUTTON_MOTION,
            Self::Filter(filter) => 7000 + filter as isize,
            Self::ToggleFavorite => 7010,
            Self::Part(part) => 7200 + part as isize,
            Self::Profile(index) => 7100 + index as isize,
            Self::ProfileSave => 7110,
            Self::ProfileApply => 7111,
            Self::ProfileExport => 7112,
            Self::ProfileImportFile => 7113,
            Self::ProfileCopyCode => 7114,
            Self::ProfilePasteCode => 7115,
            Self::ConfigExport => 7020,
            Self::ConfigImport => 7021,
            Self::UiStyle(wheel) => 7030 + isize::from(wheel),
            Self::Submenu(section) => 8200 + section as isize,
            Self::WheelRoot => 8290,
            Self::Back => 8300,
            Self::Close => action_motion(PanelAction::Close),
        }
    }

    fn is_card(self) -> bool {
        matches!(
            self,
            Self::Outfit(_) | Self::PlayerOutfit(_) | Self::Model(_) | Self::Profile(_)
        )
    }

    fn ignore_repeated_click(self) -> bool {
        matches!(
            self,
            Self::PhotoButton(_, _)
                | Self::PhotoSaveTarget(_)
                | Self::WardrobeAction(_, _)
                | Self::Filter(_)
                | Self::ToggleFavorite
                | Self::Part(_)
                | Self::UiStyle(_)
                | Self::ProfileSave
                | Self::ProfileApply
                | Self::ProfileExport
                | Self::ProfileCopyCode
        )
    }
}

#[derive(Clone, Copy)]
struct PanelClick {
    down_at: Instant,
    x: i32,
    y: i32,
    target: PanelTarget,
}

struct ClickSequence {
    press: Option<PanelClick>,
    last: Option<PanelClick>,
}

impl ClickSequence {
    const fn new() -> Self {
        Self {
            press: None,
            last: None,
        }
    }

    fn down(&mut self, press: Option<PanelClick>) {
        if self.press.is_some()
            || press
                .zip(self.last)
                .is_none_or(|(a, b)| a.target != b.target)
        {
            self.last = None;
        }
        self.press = press;
    }

    fn cancel_drag(&mut self, hit: Option<PanelClick>, tolerance: (i32, i32)) {
        if let Some(press) = self.press {
            if hit.is_none_or(|hit| press.target != hit.target || !nearby(press, hit, tolerance)) {
                *self = Self::new();
            }
        }
    }

    fn up(
        &mut self,
        hit: Option<PanelClick>,
        interval: Duration,
        double_click_box: (i32, i32),
        drag_tolerance: (i32, i32),
    ) -> Option<(PanelTarget, bool)> {
        self.cancel_drag(hit, drag_tolerance);
        let previous = self.last.take();
        let press = self.press.take()?;
        let paired = panel_double_click(
            previous,
            press,
            interval,
            double_click_box.0,
            double_click_box.1,
        );
        if press.target.is_card() {
            if !paired {
                self.last = Some(press);
            }
            Some((press.target, paired))
        } else if press.target.ignore_repeated_click() {
            self.last = Some(press);
            (!paired).then_some((press.target, false))
        } else {
            Some((press.target, false))
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PanelTab {
    Wardrobe = 0,
    Protagonist = 2,
    PlayerOutfits = 3,
    Profiles = 4,
    Mix = 5,
    Settings = 6,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelAction {
    Apply,
    OpenPlayerOutfits,
    ApplyPlayerOutfit,
    SavePlayerOutfit,
    Naked,
    ToggleOutfit,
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
    RestoreOriginal,
    ExportDiagnostics,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ClothingPart {
    Whole,
    Top,
    Bottom,
    Feet,
    Socks,
    Full,
    Outer,
}

impl ClothingPart {
    pub fn label(self) -> &'static str {
        match self {
            Self::Whole => "整套",
            Self::Top => "上衣",
            Self::Bottom => "下装",
            Self::Feet => "鞋子",
            Self::Socks => "袜子",
            Self::Full => "连体装",
            Self::Outer => "外套",
        }
    }

    const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Top,
            2 => Self::Bottom,
            3 => Self::Feet,
            4 => Self::Socks,
            5 => Self::Full,
            6 => Self::Outer,
            _ => Self::Whole,
        }
    }
}

impl PanelAction {
    fn code(self) -> isize {
        match self {
            Self::Apply => 1,
            Self::OpenPlayerOutfits => 82,
            Self::ApplyPlayerOutfit => 83,
            Self::SavePlayerOutfit => 84,
            Self::Naked => 2,
            Self::ToggleOutfit => 3,
            Self::Close => 4,
            Self::RestoreFitnessBody => 5,
            Self::SelectMandy => 6,
            Self::SelectLucia => 7,
            Self::SelectVicki => 8,
            Self::SelectBailey => 9,
            Self::SelectPhoto(i) => SELECT_PHOTO_BASE + i as isize,
            Self::SearchPhoto(i) => SEARCH_PHOTO_BASE + i as isize,
            Self::ConfirmPhoto(i) => CONFIRM_PHOTO_BASE + i as isize,
            Self::DeletePhoto(i) => DELETE_PHOTO_BASE + i as isize,
            Self::ConfirmPreview => 80,
            Self::CancelPreview => 81,
            Self::RestoreOriginal => 85,
            Self::ExportDiagnostics => 86,
        }
    }

    fn from_code(code: isize) -> Option<Self> {
        match code {
            1 => Some(Self::Apply),
            82 => Some(Self::OpenPlayerOutfits),
            83 => Some(Self::ApplyPlayerOutfit),
            84 => Some(Self::SavePlayerOutfit),
            2 => Some(Self::Naked),
            3 => Some(Self::ToggleOutfit),
            4 => Some(Self::Close),
            5 => Some(Self::RestoreFitnessBody),
            6 => Some(Self::SelectMandy),
            7 => Some(Self::SelectLucia),
            8 => Some(Self::SelectVicki),
            9 => Some(Self::SelectBailey),
            80 => Some(Self::ConfirmPreview),
            81 => Some(Self::CancelPreview),
            85 => Some(Self::RestoreOriginal),
            86 => Some(Self::ExportDiagnostics),
            _ => [
                (SELECT_PHOTO_BASE, Self::SelectPhoto as fn(usize) -> Self),
                (SEARCH_PHOTO_BASE, Self::SearchPhoto),
                (CONFIRM_PHOTO_BASE, Self::ConfirmPhoto),
                (DELETE_PHOTO_BASE, Self::DeletePhoto),
            ]
            .into_iter()
            .find_map(|(base, action)| {
                let end = base + photos::SLOTS.len() as isize;
                (base..end)
                    .contains(&code)
                    .then(|| action((code - base) as usize))
            }),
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

fn compact_binding_key(name: &str) -> Option<u32> {
    let name = name.trim().trim_matches(['"', '\'']);
    if name.is_empty() {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let key = match lower.as_str() {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" | "return" => 0x0d,
        "shift" => 0x10,
        "ctrl" | "control" => 0x11,
        "alt" => 0x12,
        "esc" | "escape" => 0x1b,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        _ if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() => {
            name.chars().next()?.to_ascii_uppercase() as u32
        }
        _ if lower.starts_with('f') => {
            let number = lower[1..].parse::<u32>().ok()?;
            if (1..=24).contains(&number) {
                0x6f + number
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(key)
}

fn push_binding_keys(target: &mut Vec<u32>, value: &str) {
    for key in value.split(',').filter_map(compact_binding_key) {
        if !target.contains(&key) {
            target.push(key);
        }
    }
}

fn parse_panel_bindings(text: &str) -> PanelKeyBindings {
    let mut bindings = PanelKeyBindings::default();
    for raw_line in text.lines() {
        let line = raw_line.split(['#', ';']).next().unwrap_or("").trim();
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let field = match name.trim().to_ascii_lowercase().as_str() {
            "moveup" | "dpadup" | "lookup" => &mut bindings.up,
            "movedown" | "dpaddown" | "lookdown" => &mut bindings.down,
            "moveleft" | "dpadleft" | "lookleft" => &mut bindings.left,
            "moveright" | "dpadright" | "lookright" => &mut bindings.right,
            "a" => &mut bindings.confirm,
            "b" | "menu" => &mut bindings.cancel,
            _ => continue,
        };
        push_binding_keys(field, value);
    }
    push_binding_keys(&mut bindings.up, "W, Up");
    push_binding_keys(&mut bindings.down, "S, Down");
    push_binding_keys(&mut bindings.left, "A, Left");
    push_binding_keys(&mut bindings.right, "D, Right");
    push_binding_keys(&mut bindings.confirm, "Enter, Space");
    push_binding_keys(&mut bindings.cancel, "Esc, Backspace");
    bindings
}

fn load_panel_bindings() -> PanelKeyBindings {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.parent() {
            candidates.push(root.join("bindings.ini"));
            candidates.push(root.join("Vodka").join("bindings.ini"));
            candidates.push(root.join("Larp").join("bindings.ini"));
            if let Some(parent) = root.parent() {
                candidates.push(parent.join("bindings.ini"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("Vodka").join("bindings.ini"));
        candidates.push(cwd.join("bindings.ini"));
    }
    for path in candidates {
        if let Ok(text) = std::fs::read_to_string(path) {
            return parse_panel_bindings(&text);
        }
    }
    parse_panel_bindings("")
}

fn panel_bindings() -> PanelKeyBindings {
    let mut cached = PANEL_KEY_BINDINGS.lock().unwrap_or_else(|e| e.into_inner());
    cached.get_or_insert_with(load_panel_bindings).clone()
}

#[derive(Clone, Copy)]
struct Sdl3PanelGamepadApi {
    get_gamepads: unsafe extern "C" fn(*mut i32) -> *mut u32,
    get_gamepad_from_id: unsafe extern "C" fn(u32) -> *mut std::ffi::c_void,
    get_gamepad_button: unsafe extern "C" fn(*mut std::ffi::c_void, i32) -> u8,
    get_gamepad_axis: unsafe extern "C" fn(*mut std::ffi::c_void, i32) -> i16,
    get_gamepad_type_for_id: Option<unsafe extern "C" fn(u32) -> i32>,
    get_gamepad_name_for_id: Option<unsafe extern "C" fn(u32) -> *const std::os::raw::c_char>,
    free: unsafe extern "C" fn(*mut std::ffi::c_void),
}

static SDL3_PANEL_GAMEPAD_API: OnceLock<Option<Sdl3PanelGamepadApi>> = OnceLock::new();

fn sdl3_panel_gamepad_api() -> Option<&'static Sdl3PanelGamepadApi> {
    SDL3_PANEL_GAMEPAD_API
        .get_or_init(|| {
            use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

            let module_name = [
                b'S' as u16,
                b'D' as u16,
                b'L' as u16,
                b'3' as u16,
                b'.' as u16,
                b'd' as u16,
                b'l' as u16,
                b'l' as u16,
                0,
            ];
            let module = unsafe { GetModuleHandleW(module_name.as_ptr()) };
            if module.is_null() {
                return None;
            }
            let get_gamepads = unsafe { GetProcAddress(module, b"SDL_GetGamepads\0".as_ptr())? };
            let get_gamepad_from_id =
                unsafe { GetProcAddress(module, b"SDL_GetGamepadFromID\0".as_ptr())? };
            let get_gamepad_button =
                unsafe { GetProcAddress(module, b"SDL_GetGamepadButton\0".as_ptr())? };
            let get_gamepad_axis =
                unsafe { GetProcAddress(module, b"SDL_GetGamepadAxis\0".as_ptr())? };
            let get_gamepad_type_for_id =
                unsafe { GetProcAddress(module, b"SDL_GetGamepadTypeForID\0".as_ptr()) };
            let get_gamepad_name_for_id =
                unsafe { GetProcAddress(module, b"SDL_GetGamepadNameForID\0".as_ptr()) };
            let free = unsafe { GetProcAddress(module, b"SDL_free\0".as_ptr())? };
            Some(unsafe {
                Sdl3PanelGamepadApi {
                    get_gamepads: std::mem::transmute(get_gamepads),
                    get_gamepad_from_id: std::mem::transmute(get_gamepad_from_id),
                    get_gamepad_button: std::mem::transmute(get_gamepad_button),
                    get_gamepad_axis: std::mem::transmute(get_gamepad_axis),
                    get_gamepad_type_for_id: get_gamepad_type_for_id
                        .map(|pointer| std::mem::transmute(pointer)),
                    get_gamepad_name_for_id: get_gamepad_name_for_id
                        .map(|pointer| std::mem::transmute(pointer)),
                    free: std::mem::transmute(free),
                }
            })
        })
        .as_ref()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
enum GamepadFamily {
    #[default]
    Generic = 0,
    Xbox = 1,
    PlayStation = 2,
    Nintendo = 3,
}

impl GamepadFamily {
    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Xbox,
            2 => Self::PlayStation,
            3 => Self::Nintendo,
            _ => Self::Generic,
        }
    }

    fn from_sdl_type(kind: i32) -> Option<Self> {
        match kind {
            2 | 3 => Some(Self::Xbox),
            4..=6 => Some(Self::PlayStation),
            7..=10 => Some(Self::Nintendo),
            _ => None,
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if [
            "playstation",
            "dualsense",
            "dualshock",
            "sony",
            "ps4",
            "ps5",
        ]
        .iter()
        .any(|needle| name.contains(needle))
        {
            Some(Self::PlayStation)
        } else if ["nintendo", "switch", "joy-con", "joycon", "gamecube"]
            .iter()
            .any(|needle| name.contains(needle))
        {
            Some(Self::Nintendo)
        } else if ["xbox", "xinput"]
            .iter()
            .any(|needle| name.contains(needle))
        {
            Some(Self::Xbox)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
struct GamepadPrompts {
    device: &'static str,
    confirm: &'static str,
    back: &'static str,
    favorite: &'static str,
    open: &'static str,
}

fn gamepad_prompts_for(family: GamepadFamily) -> GamepadPrompts {
    match family {
        GamepadFamily::Xbox => GamepadPrompts {
            device: "Xbox",
            confirm: "A",
            back: "B",
            favorite: "X",
            open: "LB+LT+A",
        },
        GamepadFamily::PlayStation => GamepadPrompts {
            device: "PlayStation",
            confirm: "×",
            back: "○",
            favorite: "□",
            open: "L1+L2+×",
        },
        GamepadFamily::Nintendo => GamepadPrompts {
            device: "Nintendo Switch",
            confirm: "B",
            back: "A",
            favorite: "Y",
            open: "L+ZL+B",
        },
        GamepadFamily::Generic => GamepadPrompts {
            device: "Gamepad",
            confirm: "A",
            back: "B",
            favorite: "X",
            open: "L1+L2+A",
        },
    }
}

fn active_gamepad_prompts() -> GamepadPrompts {
    gamepad_prompts_for(GamepadFamily::from_code(GAMEPAD_FAMILY.load(Relaxed)))
}

#[derive(Clone, Copy, Default)]
struct PanelGamepadState {
    confirm: bool,
    cancel: bool,
    favorite: bool,
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    open_chord: bool,
    connected: bool,
    family: Option<GamepadFamily>,
}

impl PanelGamepadState {
    fn merged(self, other: Self) -> Self {
        Self {
            confirm: self.confirm || other.confirm,
            cancel: self.cancel || other.cancel,
            favorite: self.favorite || other.favorite,
            up: self.up || other.up,
            down: self.down || other.down,
            left: self.left || other.left,
            right: self.right || other.right,
            open_chord: self.open_chord || other.open_chord,
            connected: self.connected || other.connected,
            family: self.family.or(other.family),
        }
    }
}

fn gamepad_open_chord_pressed(confirm: bool, left_shoulder: bool, left_trigger: bool) -> bool {
    confirm && left_shoulder && left_trigger
}

fn sdl3_gamepad_family(api: &Sdl3PanelGamepadApi, id: u32) -> Option<GamepadFamily> {
    if let Some(get_name) = api.get_gamepad_name_for_id {
        let pointer = unsafe { get_name(id) };
        if !pointer.is_null() {
            let name = unsafe { std::ffi::CStr::from_ptr(pointer) }.to_string_lossy();
            if let Some(family) = GamepadFamily::from_name(&name) {
                return Some(family);
            }
        }
    }
    api.get_gamepad_type_for_id
        .and_then(|get_type| GamepadFamily::from_sdl_type(unsafe { get_type(id) }))
}

fn sdl3_panel_gamepad_state() -> PanelGamepadState {
    let Some(api) = sdl3_panel_gamepad_api() else {
        return PanelGamepadState::default();
    };
    let mut count = 0;
    let list = unsafe { (api.get_gamepads)(&mut count) };
    if list.is_null() {
        return PanelGamepadState::default();
    }
    let mut state = PanelGamepadState::default();
    for index in 0..count.max(0) as usize {
        let id = unsafe { list.add(index).read() };
        let gamepad = unsafe { (api.get_gamepad_from_id)(id) };
        if gamepad.is_null() {
            continue;
        }
        state.connected = true;
        if state.family.is_none() {
            state.family = sdl3_gamepad_family(api, id);
        }
        let button = |code: i32| unsafe { (api.get_gamepad_button)(gamepad, code) } != 0;
        let axis = |code: i32| unsafe { (api.get_gamepad_axis)(gamepad, code) };
        state.confirm |= button(0); // South / A
        state.cancel |= button(1); // East / B
        state.favorite |= button(2); // West / X
        state.up |= button(11) || axis(1) < -18_000 || axis(3) < -18_000;
        state.down |= button(12) || axis(1) > 18_000 || axis(3) > 18_000;
        state.left |= button(13) || axis(0) < -18_000 || axis(2) < -18_000;
        state.right |= button(14) || axis(0) > 18_000 || axis(2) > 18_000;
        state.open_chord |= gamepad_open_chord_pressed(
            button(0),
            button(9),        // Left shoulder / L1
            axis(4) > 18_000, // Left trigger / L2
        );
    }
    unsafe { (api.free)(list.cast()) };
    state
}

fn xinput_panel_gamepad_state() -> PanelGamepadState {
    use windows_sys::Win32::UI::Input::XboxController::{
        XInputGetState, XINPUT_STATE, XUSER_MAX_COUNT,
    };

    let mut combined = PanelGamepadState::default();
    for index in 0..XUSER_MAX_COUNT {
        let mut raw = XINPUT_STATE::default();
        if unsafe { XInputGetState(index, &mut raw) } != 0 {
            continue;
        }
        let buttons = raw.Gamepad.wButtons as u32;
        let current = PanelGamepadState {
            confirm: buttons & 0x1000 != 0,  // A
            cancel: buttons & 0x2000 != 0,   // B
            favorite: buttons & 0x4000 != 0, // X / West
            up: buttons & 0x0001 != 0
                || raw.Gamepad.sThumbLY > 18_000
                || raw.Gamepad.sThumbRY > 18_000,
            down: buttons & 0x0002 != 0
                || raw.Gamepad.sThumbLY < -18_000
                || raw.Gamepad.sThumbRY < -18_000,
            left: buttons & 0x0004 != 0
                || raw.Gamepad.sThumbLX < -18_000
                || raw.Gamepad.sThumbRX < -18_000,
            right: buttons & 0x0008 != 0
                || raw.Gamepad.sThumbLX > 18_000
                || raw.Gamepad.sThumbRX > 18_000,
            open_chord: gamepad_open_chord_pressed(
                buttons & 0x1000 != 0,
                buttons & 0x0100 != 0,         // Left shoulder / L1
                raw.Gamepad.bLeftTrigger > 96, // Left trigger / L2
            ),
            connected: true,
            family: Some(GamepadFamily::Xbox),
        };
        combined = combined.merged(current);
    }
    combined
}

fn panel_gamepad_state() -> PanelGamepadState {
    let xinput = xinput_panel_gamepad_state();
    let sdl = sdl3_panel_gamepad_state();
    let mut combined = xinput.merged(sdl);
    // SDL can identify PlayStation and Nintendo controllers that XInput wrappers report as Xbox.
    // Prefer a specific SDL family when one is available.
    if let Some(family) = sdl
        .family
        .filter(|family| *family != GamepadFamily::Generic)
    {
        combined.family = Some(family);
    }
    combined
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum CompactGamepadAction {
    None = 0,
    Up = 1,
    Down = 2,
    Left = 3,
    Right = 4,
    Confirm = 5,
    Cancel = 6,
    Favorite = 7,
}

fn compact_gamepad_action_from_state(state: PanelGamepadState) -> CompactGamepadAction {
    if state.confirm {
        CompactGamepadAction::Confirm
    } else if state.cancel {
        CompactGamepadAction::Cancel
    } else if state.favorite {
        CompactGamepadAction::Favorite
    } else if state.down {
        CompactGamepadAction::Down
    } else if state.up {
        CompactGamepadAction::Up
    } else if state.right {
        CompactGamepadAction::Right
    } else if state.left {
        CompactGamepadAction::Left
    } else {
        CompactGamepadAction::None
    }
}

fn compact_gamepad_action() -> CompactGamepadAction {
    compact_gamepad_action_from_state(panel_gamepad_state())
}

fn poll_compact_gamepad() {
    let state = panel_gamepad_state();
    let family = if state.connected {
        state.family.unwrap_or(GamepadFamily::Generic)
    } else {
        GamepadFamily::Generic
    };
    GAMEPAD_FAMILY.store(family as u8, Relaxed);
    let chord_was_down = GAMEPAD_OPEN_CHORD_DOWN.swap(state.open_chord, Relaxed);
    if state.open_chord && !chord_was_down {
        let was_open = OPEN.load(Relaxed);
        if was_open || foreground_is_this_process() {
            toggle();
            GAMEPAD_PANEL_RELEASE_WAIT.store(!was_open && OPEN.load(Relaxed), Relaxed);
        }
        GAMEPAD_NAV_MASK.store(0, Relaxed);
        *GAMEPAD_NAV_REPEAT_AT
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        return;
    }
    if !OPEN.load(Relaxed) {
        GAMEPAD_NAV_MASK.store(0, Relaxed);
        *GAMEPAD_NAV_REPEAT_AT
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        return;
    }
    if GAMEPAD_PANEL_RELEASE_WAIT.load(Relaxed) {
        GAMEPAD_NAV_MASK.store(0, Relaxed);
        *GAMEPAD_NAV_REPEAT_AT
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        if !state.open_chord && !state.confirm && !state.favorite {
            GAMEPAD_PANEL_RELEASE_WAIT.store(false, Relaxed);
        }
        return;
    }
    let action = compact_gamepad_action_from_state(state) as u32;
    let previous = GAMEPAD_NAV_MASK.swap(action, Relaxed);
    let now = Instant::now();
    let mut repeat_at = GAMEPAD_NAV_REPEAT_AT
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let directional =
        (CompactGamepadAction::Up as u32..=CompactGamepadAction::Right as u32).contains(&action);
    let fire = action != 0
        && (action != previous
            || (directional && repeat_at.is_some_and(|deadline| now >= deadline)));
    if !fire {
        if action == 0 {
            *repeat_at = None;
        }
        return;
    }
    apply_panel_nav_event(match action {
        1 => PanelNavEvent::Up,
        2 => PanelNavEvent::Down,
        3 => PanelNavEvent::Left,
        4 => PanelNavEvent::Right,
        5 => PanelNavEvent::Confirm,
        6 => PanelNavEvent::Cancel,
        7 => PanelNavEvent::ToggleFavorite,
        _ => return,
    });
    *repeat_at = directional.then(|| now + Duration::from_millis(130));
}

fn compact_tab_index(tab: PanelTab) -> usize {
    PANEL_TABS
        .iter()
        .position(|(candidate, _)| *candidate == tab)
        .unwrap_or(0)
}

fn compact_tab_rect(tab: PanelTab) -> RECT {
    rect(
        16 + compact_tab_index(tab) as i32 * (COMPACT_TAB_W + COMPACT_TAB_GAP),
        COMPACT_TAB_Y,
        COMPACT_TAB_W,
        COMPACT_TAB_H,
    )
}

fn compact_language_rect() -> RECT {
    rect(316, 12, 96, 28)
}

fn compact_row_rect(visible: usize) -> RECT {
    rect(
        COMPACT_LIST_X,
        COMPACT_LIST_Y + visible as i32 * (COMPACT_ROW_H + COMPACT_ROW_GAP),
        COMPACT_LIST_W,
        COMPACT_ROW_H,
    )
}

fn wheel_hint_panel_rect(layout: WheelLayout) -> RECT {
    rect(
        (layout.width - WHEEL_HINT_W - WHEEL_HINT_MARGIN).max(0),
        (layout.height - WHEEL_HINT_H - WHEEL_HINT_MARGIN).max(0),
        WHEEL_HINT_W,
        WHEEL_HINT_H,
    )
}

fn compact_list_panel_rect() -> RECT {
    rect(
        COMPACT_LIST_PANEL_X,
        COMPACT_LIST_PANEL_Y,
        COMPACT_LIST_PANEL_W,
        COMPACT_LIST_PANEL_H,
    )
}

fn compact_footer_panel_rect() -> RECT {
    rect(
        COMPACT_FOOTER_PANEL_X,
        COMPACT_FOOTER_PANEL_Y,
        COMPACT_FOOTER_PANEL_W,
        COMPACT_FOOTER_PANEL_H,
    )
}

fn compact_window_start(focus: usize, len: usize) -> usize {
    if len <= COMPACT_VISIBLE_ROWS {
        return 0;
    }
    focus
        .saturating_sub(COMPACT_VISIBLE_ROWS / 2)
        .min(len - COMPACT_VISIBLE_ROWS)
}

fn wheel_window_start(focus: usize, len: usize) -> usize {
    let visible = WHEEL_VISIBLE_ITEMS.min(len);
    if len <= visible {
        return 0;
    }
    (focus / visible) * visible
}

fn wheel_visible_count(start: usize, len: usize) -> usize {
    WHEEL_VISIBLE_ITEMS.min(len.saturating_sub(start))
}

fn compact_submenu_item(
    section: CompactSection,
    title: impl Into<String>,
    detail: impl Into<String>,
) -> CompactItem {
    CompactItem::new(PanelTarget::Submenu(section), title, detail)
}

fn compact_back_item(parent: CompactSection) -> CompactItem {
    CompactItem::new(
        PanelTarget::Back,
        "返回上级",
        format!("返回 {}", compact_section_label(parent)),
    )
}

fn compact_outfit_item(slot: usize) -> CompactItem {
    let selected = visible_outfit_selection();
    let loaded = slot_resources_loaded(slot);
    let has_part =
        panel_tab() != PanelTab::Mix || crate::wears::guest_outfit_has_part(slot, selected_part());
    let state = if !has_part {
        "缺部件"
    } else if loaded {
        "已拥有"
    } else {
        "未加载"
    };
    let detail = if settings::is_native_slot(slot) {
        format!("原版套装 · {state}")
    } else {
        guest_outfit(slot).map_or_else(
            || format!("未知来源 · {state}"),
            |outfit| format!("{} · {state}", outfit.category),
        )
    };
    CompactItem::new(
        PanelTarget::Outfit(slot),
        shorten(&entry_label(slot), 30),
        detail,
    )
    .enabled(has_part)
    .active(selected == Some(slot))
}

fn compact_model_item(
    action: PanelAction,
    id: &str,
    label: &str,
    detail: &str,
    current: &settings::Character,
    current_custom: Option<usize>,
    selected: Option<PanelAction>,
) -> CompactItem {
    let saved = !matches!(action, PanelAction::SelectPhoto(i) if photos::get(i).is_none());
    let active = model_card_is_current(action, id, current.id, current_custom);
    let state = if active {
        "使用中"
    } else if saved {
        "确认后选择"
    } else {
        "空槽"
    };
    CompactItem::new(
        PanelTarget::Model(action),
        label,
        format!("{detail} · {state}"),
    )
    .active(active || selected == Some(action))
    .status_dot_if(matches!(action, PanelAction::SelectPhoto(_)), saved)
}

fn saved_custom_slots(start: usize, count: usize) -> usize {
    (start..start + count)
        .filter(|slot| photos::get(*slot).is_some())
        .count()
}

fn compact_items() -> Vec<CompactItem> {
    let section = compact_section();
    let standard_back = section.parent().map(compact_back_item);
    let mut items = Vec::new();
    match section {
        CompactSection::WardrobeRoot => {
            items.push(compact_submenu_item(
                CompactSection::WardrobeNative,
                "原版套装",
                format!("{} 套", settings::NATIVE_PRESET_SLOTS),
            ));
            items.push(compact_submenu_item(
                CompactSection::WardrobeCatalog,
                "精选服装",
                format!("{} 套", roster::GUEST_OUTFITS.len()),
            ));
            items.push(compact_submenu_item(
                CompactSection::WardrobeFavorites,
                "我的收藏",
                format!("{} 套", settings::favorite_outfit_slots().len()),
            ));
            items.push(compact_submenu_item(
                CompactSection::WardrobeRecent,
                "最近使用",
                format!("{} 套", settings::recent_outfit_slots().len()),
            ));
            items.push(CompactItem::new(
                PanelTarget::WardrobeAction(PanelAction::OpenPlayerOutfits, None),
                "我的套装",
                "保存穿搭与配置",
            ));
            items.push(compact_submenu_item(
                CompactSection::WardrobeActions,
                "服装操作",
                "穿戴、裸装、切换与关闭",
            ));
        }
        CompactSection::WardrobeNative => {
            items.extend(standard_back);
            for slot in 0..settings::NATIVE_PRESET_SLOTS {
                items.push(compact_outfit_item(slot));
            }
        }
        CompactSection::WardrobeCatalog
        | CompactSection::WardrobeFavorites
        | CompactSection::WardrobeRecent => {
            items.extend(standard_back);
            for slot in browsable_wardrobe_slots() {
                items.push(compact_outfit_item(slot));
            }
            let (current, pages) = page_position(PanelTab::Wardrobe);
            if pages > 1 {
                items.push(
                    CompactItem::new(
                        PanelTarget::Page(PanelTab::Wardrobe, PageDirection::Previous),
                        "上一页",
                        format!("{} / {pages}", current + 1),
                    )
                    .enabled(current > 0),
                );
                items.push(
                    CompactItem::new(
                        PanelTarget::Page(PanelTab::Wardrobe, PageDirection::Next),
                        "下一页",
                        format!("{} / {pages}", current + 1),
                    )
                    .enabled(current + 1 < pages),
                );
            }
        }
        CompactSection::WardrobeActions => {
            items.extend(standard_back);
            let selected = selected_slot();
            items.push(
                CompactItem::new(
                    PanelTarget::WardrobeAction(PanelAction::Apply, Some(selected)),
                    "穿戴所选服装",
                    entry_label(selected),
                )
                .enabled(outfit_can_apply(selected)),
            );
            items.push(
                CompactItem::new(
                    PanelTarget::ToggleFavorite,
                    if settings::is_favorite_outfit(selected) {
                        "取消收藏当前服装"
                    } else {
                        "收藏当前服装"
                    },
                    "",
                )
                .enabled(true),
            );
            items.push(
                CompactItem::new(
                    PanelTarget::WardrobeAction(PanelAction::Naked, None),
                    "裸装",
                    "",
                )
                .danger(true),
            );
            items.push(CompactItem::new(
                PanelTarget::WardrobeAction(PanelAction::ToggleOutfit, None),
                "切换衣服",
                "",
            ));
            items.push(CompactItem::new(
                PanelTarget::WardrobeAction(PanelAction::OpenPlayerOutfits, None),
                "打开我的套装",
                "",
            ));
            items.push(CompactItem::new(PanelTarget::Close, "关闭面板", ""));
        }
        CompactSection::MixRoot => {
            items.push(compact_submenu_item(
                CompactSection::MixParts,
                "选择替换部位",
                selected_part().label(),
            ));
            items.push(compact_submenu_item(
                CompactSection::MixCatalog,
                "浏览可混搭服装",
                format!("{} 套精选", roster::GUEST_OUTFITS.len()),
            ));
            items.push(compact_submenu_item(
                CompactSection::MixActions,
                "穿戴与操作",
                "应用所选部件",
            ));
        }
        CompactSection::MixParts => {
            items.extend(standard_back);
            for part in MIX_PARTS {
                items.push(
                    CompactItem::new(
                        PanelTarget::Part(part),
                        part.label(),
                        if selected_part() == part {
                            "当前部件"
                        } else {
                            "切换替换部件"
                        },
                    )
                    .active(selected_part() == part),
                );
            }
        }
        CompactSection::MixCatalog => {
            items.extend(standard_back);
            for slot in browsable_wardrobe_slots() {
                items.push(compact_outfit_item(slot));
            }
            let (current, pages) = page_position(PanelTab::Mix);
            if pages > 1 {
                items.push(
                    CompactItem::new(
                        PanelTarget::Page(PanelTab::Mix, PageDirection::Previous),
                        "上一页",
                        format!("{} / {pages}", current + 1),
                    )
                    .enabled(current > 0),
                );
                items.push(
                    CompactItem::new(
                        PanelTarget::Page(PanelTab::Mix, PageDirection::Next),
                        "下一页",
                        format!("{} / {pages}", current + 1),
                    )
                    .enabled(current + 1 < pages),
                );
            }
        }
        CompactSection::MixActions => {
            items.extend(standard_back);
            let selected = selected_slot();
            items.push(
                CompactItem::new(
                    PanelTarget::WardrobeAction(PanelAction::Apply, Some(selected)),
                    "穿戴所选部件",
                    format!("{} · {}", selected_part().label(), entry_label(selected)),
                )
                .enabled(outfit_can_apply(selected)),
            );
            items.push(
                CompactItem::new(
                    PanelTarget::WardrobeAction(PanelAction::Naked, None),
                    "裸装",
                    "",
                )
                .danger(true),
            );
            items.push(CompactItem::new(
                PanelTarget::WardrobeAction(PanelAction::ToggleOutfit, None),
                "切换衣服",
                "",
            ));
            items.push(CompactItem::new(
                PanelTarget::WardrobeAction(PanelAction::OpenPlayerOutfits, None),
                "打开我的套装",
                "",
            ));
            items.push(CompactItem::new(PanelTarget::Close, "关闭面板", ""));
        }
        CompactSection::ModelsRoot => {
            let current_custom = settings::custom_model();
            items.push(
                compact_submenu_item(
                    CompactSection::ModelsBuiltin,
                    "内置模型",
                    "Mandy / Lucia / Vicki / Bailey",
                )
                .active(current_custom.is_none()),
            );
            items.push(
                compact_submenu_item(
                    CompactSection::ModelsCustom01,
                    "自定义模型 1–10",
                    format!("{}/10 已保存", saved_custom_slots(0, 10)),
                )
                .active(current_custom.is_some_and(|slot| slot < 10)),
            );
            items.push(
                compact_submenu_item(
                    CompactSection::ModelsCustom11,
                    "自定义模型 11–20",
                    format!("{}/10 已保存", saved_custom_slots(10, 10)),
                )
                .active(current_custom.is_some_and(|slot| (10..20).contains(&slot))),
            );
            items.push(
                compact_submenu_item(
                    CompactSection::ModelsCustom21,
                    "自定义模型 21–30",
                    format!("{}/10 已保存", saved_custom_slots(20, 10)),
                )
                .active(current_custom.is_some_and(|slot| slot >= 20)),
            );
            items.push(compact_submenu_item(
                CompactSection::ModelsManage,
                "应用与槽位管理",
                "应用模型、查找、保存、删除",
            ));
            items.push(compact_submenu_item(
                CompactSection::ModelsMaintenance,
                "恢复与诊断",
                "完整恢复、导出日志、关闭",
            ));
        }
        CompactSection::ModelsBuiltin => {
            items.extend(standard_back);
            let current = settings::character(0);
            let current_custom = settings::custom_model();
            let selected = selected_protagonist_action();
            for &(action, id, label, detail) in BUILTIN_CARDS.iter() {
                items.push(compact_model_item(
                    action,
                    id,
                    label,
                    detail,
                    &current,
                    current_custom,
                    selected,
                ));
            }
        }
        CompactSection::ModelsCustom01
        | CompactSection::ModelsCustom11
        | CompactSection::ModelsCustom21 => {
            items.extend(standard_back);
            let start = match section {
                CompactSection::ModelsCustom01 => 0,
                CompactSection::ModelsCustom11 => 10,
                _ => 20,
            };
            let current = settings::character(0);
            let current_custom = settings::custom_model();
            let selected = selected_protagonist_action();
            for slot in start..start + 10 {
                let (action, id, label, detail) = PROTAGONIST_CARDS[BUILTIN_CARDS.len() + slot];
                items.push(compact_model_item(
                    action,
                    id,
                    label,
                    detail,
                    &current,
                    current_custom,
                    selected,
                ));
            }
        }
        CompactSection::ModelsManage => {
            items.extend(standard_back);
            let apply_target = selected_model_to_apply()
                .map(|(action, _)| PanelTarget::ApplyModel(action))
                .unwrap_or(PanelTarget::ApplyModel(PanelAction::SelectMandy));
            items.push(
                CompactItem::new(
                    apply_target,
                    "应用所选模型",
                    selected_model_to_apply().map_or("先选择可用模型", |(_, name)| name),
                )
                .enabled(selected_model_to_apply().is_some()),
            );
            if let Some(slot) = selected_photo() {
                let english = settings::ui_is_english();
                let slot_number = slot + 1;
                let saved = photos::get(slot).is_some();
                let save_target = photo_save_target(slot);
                let save_slot_number = save_target + 1;
                let save_target_saved = photos::get(save_target).is_some();
                let candidate = photos::active_candidate_summary();
                let overwrite_armed = photo_action_armed(&PHOTO_OVERWRITE_ARMED, save_target);
                let delete_armed = photo_action_armed(&PHOTO_DELETE_ARMED, slot);
                for index in 0..PHOTO_BUTTONS.len() {
                    let (title, detail) = match index {
                        0 => (
                            if english {
                                "Scan Nearby"
                            } else {
                                "扫描附近"
                            }
                            .to_owned(),
                            if english {
                                format!("Target: Slot {slot_number} · within 12 m")
                            } else {
                                format!("目标：槽 {slot_number} · 12 米内")
                            },
                        ),
                        1 => (
                            if english {
                                "Next Candidate"
                            } else {
                                "下一个候选"
                            }
                            .to_owned(),
                            candidate.clone().unwrap_or_else(|| {
                                if english {
                                    "Scan first"
                                } else {
                                    "先扫描附近角色"
                                }
                                .to_owned()
                            }),
                        ),
                        2 if overwrite_armed => (
                            if english {
                                "Confirm Overwrite"
                            } else {
                                "再次确认覆盖"
                            }
                            .to_owned(),
                            if english {
                                format!("Overwrites saved model in Slot {save_slot_number}")
                            } else {
                                format!("将覆盖槽 {save_slot_number} 原角色")
                            },
                        ),
                        2 => (
                            if english {
                                format!("Save to Slot {save_slot_number}")
                            } else {
                                format!("保存到槽 {save_slot_number}")
                            },
                            if candidate.is_some() {
                                if save_target_saved {
                                    if english {
                                        "Saved model · confirmation required"
                                    } else {
                                        "已有记录 · 需确认覆盖"
                                    }
                                    .to_owned()
                                } else if english {
                                    "Empty slot · save and apply".to_owned()
                                } else {
                                    "空槽 · 保存后立即应用".to_owned()
                                }
                            } else {
                                if english {
                                    "Scan first"
                                } else {
                                    "先扫描附近角色"
                                }
                                .to_owned()
                            },
                        ),
                        3 => (
                            if english {
                                format!("Apply Slot {slot_number}")
                            } else {
                                format!("应用槽 {slot_number}")
                            },
                            if english {
                                "Apply only · record unchanged"
                            } else {
                                "仅应用该槽 · 不修改记录"
                            }
                            .to_owned(),
                        ),
                        4 if delete_armed => (
                            if english {
                                "Confirm Delete"
                            } else {
                                "再次确认删除"
                            }
                            .to_owned(),
                            if english {
                                format!("Click again to delete Slot {slot_number}")
                            } else {
                                format!("再次点击删除槽 {slot_number}")
                            },
                        ),
                        4 => (
                            if english {
                                format!("Delete Slot {slot_number}")
                            } else {
                                format!("删除槽 {slot_number}")
                            },
                            if saved {
                                if english {
                                    "Model + cache · confirmation required"
                                } else {
                                    "角色和缓存 · 需二次确认"
                                }
                                .to_owned()
                            } else if english {
                                "Empty slot cannot be deleted".to_owned()
                            } else {
                                "空槽不可删除".to_owned()
                            },
                        ),
                        _ => (PHOTO_BUTTONS[index].to_owned(), String::new()),
                    };
                    let target_slot = if index == 2 { save_target } else { slot };
                    items.push(
                        CompactItem::new(
                            PanelTarget::PhotoButton(index, target_slot),
                            title,
                            detail,
                        )
                        .enabled(photo_button_enabled(index, target_slot))
                        .danger(index == 4),
                    );
                }
                items.push(compact_submenu_item(
                    CompactSection::ModelsSaveTarget,
                    "选择保存槽位",
                    format!("当前目标：槽 {save_slot_number}"),
                ));
            }
        }
        CompactSection::ModelsSaveTarget => {
            items.extend(standard_back);
            let scan_slot = selected_photo().unwrap_or(0);
            let target = photo_save_target(scan_slot);
            for slot in 0..photos::SLOTS.len() {
                let saved = photos::get(slot).is_some();
                items.push(
                    CompactItem::new(
                        PanelTarget::PhotoSaveTarget(slot),
                        format!("保存到槽 {}", slot + 1),
                        if saved {
                            "已有角色 · 将覆盖"
                        } else {
                            "空槽 · 可保存"
                        },
                    )
                    .active(slot == target)
                    .status_dot(saved),
                );
            }
        }
        CompactSection::ModelsMaintenance => {
            items.extend(standard_back);
            items.push(CompactItem::new(
                PanelTarget::WardrobeAction(PanelAction::RestoreOriginal, None),
                "完整恢复原版露西亚",
                "清理缓存并恢复",
            ));
            items.push(CompactItem::new(
                PanelTarget::WardrobeAction(PanelAction::ExportDiagnostics, None),
                "导出诊断日志",
                "排查故障",
            ));
            items.push(CompactItem::new(
                PanelTarget::Close,
                "关闭面板",
                "= 也可关闭",
            ));
        }
        CompactSection::OutfitsRoot => {
            items.push(compact_submenu_item(
                CompactSection::OutfitsSlots,
                "我的套装槽",
                format!("{} 个槽位", settings::USER_PRESET_SLOTS),
            ));
            items.push(compact_submenu_item(
                CompactSection::OutfitsActions,
                "套装与配置操作",
                "穿戴、保存、导入与导出",
            ));
        }
        CompactSection::OutfitsSlots => {
            items.extend(standard_back);
            let selected = player_outfit_slot();
            for index in 0..settings::USER_PRESET_SLOTS {
                let slot = settings::USER_PRESET_START + index;
                let filled = settings::user_preset_filled(slot);
                items.push(
                    CompactItem::new(
                        PanelTarget::PlayerOutfit(slot),
                        settings::slot_label(slot),
                        if filled { "已保存" } else { "空槽" },
                    )
                    .active(selected == Some(slot)),
                );
            }
        }
        CompactSection::OutfitsActions => {
            items.extend(standard_back);
            let apply_target = player_outfit_action(PanelAction::ApplyPlayerOutfit).unwrap_or(
                PanelTarget::WardrobeAction(PanelAction::ApplyPlayerOutfit, None),
            );
            items.push(
                CompactItem::new(apply_target, "穿戴所选套装", "")
                    .enabled(player_outfit_action(PanelAction::ApplyPlayerOutfit).is_some()),
            );
            let save_target = player_outfit_action(PanelAction::SavePlayerOutfit).unwrap_or(
                PanelTarget::WardrobeAction(PanelAction::SavePlayerOutfit, None),
            );
            items.push(
                CompactItem::new(save_target, "保存当前穿搭", "")
                    .enabled(player_outfit_action(PanelAction::SavePlayerOutfit).is_some()),
            );
            items.push(CompactItem::new(PanelTarget::ConfigExport, "导出配置", ""));
            items.push(
                CompactItem::new(PanelTarget::ConfigImport, "导入最近配置", "恢复前需确认")
                    .enabled(settings::has_settings_backup()),
            );
            items.push(CompactItem::new(PanelTarget::Close, "关闭面板", ""));
        }
        CompactSection::ProfilesRoot => {
            items.push(compact_submenu_item(
                CompactSection::ProfilesList,
                "角色档案",
                format!("{} 个档案", crate::profiles::PROFILE_KEYS.len()),
            ));
            items.push(compact_submenu_item(
                CompactSection::ProfilesActions,
                "档案操作",
                "保存、应用、导入、导出与分享",
            ));
        }
        CompactSection::ProfilesList => {
            items.extend(standard_back);
            let selected = selected_profile_index();
            let current = current_profile_index();
            for (index, &(_, label)) in crate::profiles::PROFILE_KEYS.iter().enumerate() {
                let key = profile_key_for_index(index);
                let saved = key
                    .as_deref()
                    .is_some_and(|key| crate::profiles::has_profile_file(key));
                items.push(
                    CompactItem::new(
                        PanelTarget::Profile(index),
                        label,
                        if Some(index) == current {
                            "当前角色"
                        } else if saved {
                            "已保存"
                        } else if index == 4 && key.is_none() {
                            "先切换自定义模型"
                        } else {
                            "未保存"
                        },
                    )
                    .active(selected == index)
                    .enabled(index != 4 || key.is_some()),
                );
            }
        }
        CompactSection::ProfilesActions => {
            items.extend(standard_back);
            for (index, label) in PROFILE_BUTTON_LABELS.iter().enumerate() {
                if let Some(target) = profile_button_target(index) {
                    items.push(CompactItem::new(target, *label, ""));
                }
            }
        }
        CompactSection::SettingsRoot => {
            items.push(
                CompactItem::new(PanelTarget::UiStyle(false), "列表式面板", "右上角紧凑列表")
                    .active(!settings::ui_is_wheel()),
            );
            items.push(
                CompactItem::new(
                    PanelTarget::UiStyle(true),
                    "滚轮盘面板",
                    "环形菜单 · 鼠标与手柄操作",
                )
                .active(settings::ui_is_wheel()),
            );
        }
    }
    items
}

fn wheel_items() -> Vec<CompactItem> {
    if WHEEL_ROOT.load(Relaxed) {
        WHEEL_TABS
            .iter()
            .map(|(tab, _)| {
                CompactItem::new(PanelTarget::Tab(*tab), compact_tab_label(*tab), "")
                    .active(*tab == panel_tab())
            })
            .collect()
    } else {
        wheel_scroll_items(compact_items())
    }
}

fn wheel_scroll_items(items: Vec<CompactItem>) -> Vec<CompactItem> {
    items
        .into_iter()
        .filter(|item| !matches!(item.target, PanelTarget::Page(_, _)))
        .collect()
}

fn focus_wheel_root() {
    let index = WHEEL_TABS
        .iter()
        .position(|(tab, _)| *tab == panel_tab())
        .unwrap_or(0);
    COMPACT_FOCUS.store(index as isize, Relaxed);
}

fn return_to_wheel_root() {
    WHEEL_ROOT.store(true, Relaxed);
    focus_wheel_root();
    bump_selection();
    bump_screen_transition();
    redraw();
}

fn compact_item_is_selected(target: PanelTarget) -> bool {
    match target {
        PanelTarget::Outfit(slot) => selected_slot() == slot,
        PanelTarget::PlayerOutfit(slot) => player_outfit_slot() == Some(slot),
        PanelTarget::Model(action) => selected_protagonist_action() == Some(action),
        PanelTarget::Profile(index) => selected_profile_index() == index,
        _ => false,
    }
}

fn linked_actions_section(target: PanelTarget) -> Option<CompactSection> {
    match target {
        PanelTarget::Outfit(_) if panel_tab() == PanelTab::Mix => Some(CompactSection::MixActions),
        PanelTarget::Outfit(_) => Some(CompactSection::WardrobeActions),
        PanelTarget::PlayerOutfit(_) => Some(CompactSection::OutfitsActions),
        PanelTarget::Model(_) => Some(CompactSection::ModelsManage),
        PanelTarget::Profile(_) => Some(CompactSection::ProfilesActions),
        _ => None,
    }
}

fn compact_focus_index(items: &[CompactItem]) -> usize {
    if items.is_empty() {
        return 0;
    }
    (COMPACT_FOCUS.load(Relaxed).max(0) as usize).min(items.len() - 1)
}

fn focus_compact_default() {
    let items = compact_items();
    if items.is_empty() {
        COMPACT_FOCUS.store(0, Relaxed);
        return;
    }
    let preferred = match compact_section() {
        CompactSection::WardrobeNative
        | CompactSection::WardrobeCatalog
        | CompactSection::WardrobeFavorites
        | CompactSection::WardrobeRecent
        | CompactSection::MixCatalog => Some(PanelTarget::Outfit(selected_slot())),
        CompactSection::ModelsBuiltin
        | CompactSection::ModelsCustom01
        | CompactSection::ModelsCustom11
        | CompactSection::ModelsCustom21 => selected_protagonist_action().map(PanelTarget::Model),
        CompactSection::ModelsSaveTarget => {
            let scan_slot = selected_photo().unwrap_or(0);
            Some(PanelTarget::PhotoSaveTarget(photo_save_target(scan_slot)))
        }
        CompactSection::OutfitsSlots => player_outfit_slot().map(PanelTarget::PlayerOutfit),
        CompactSection::ProfilesList => Some(PanelTarget::Profile(selected_profile_index())),
        _ => None,
    };
    let index = preferred
        .and_then(|target| {
            items
                .iter()
                .position(|item| item.target == target && item.enabled)
        })
        .or_else(|| items.iter().position(|item| item.active && item.enabled))
        .or_else(|| {
            items
                .iter()
                .position(|item| item.enabled && !matches!(item.target, PanelTarget::Back))
        })
        .or_else(|| items.iter().position(|item| item.enabled))
        .unwrap_or(0);
    COMPACT_FOCUS.store(index as isize, Relaxed);
}

fn sync_compact_focus(target: PanelTarget) {
    let items = compact_items();
    if let Some(index) = items.iter().position(|item| item.target == target) {
        COMPACT_FOCUS.store(index as isize, Relaxed);
    }
}

fn move_compact_focus(delta: isize) {
    let items = if settings::ui_is_wheel() {
        wheel_items()
    } else {
        compact_items()
    };
    if items.is_empty() {
        return;
    }
    let current = compact_focus_index(&items);
    let mut next = current as isize;
    for _ in 0..items.len() {
        next = (next + delta).clamp(0, items.len() as isize - 1);
        if items[next as usize].enabled {
            break;
        }
    }
    COMPACT_FOCUS.store(next, Relaxed);
    bump_selection();
    let item = &items[next as usize];
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = if item.detail.is_empty() {
        item.title.clone()
    } else {
        format!("{} · {}", item.title, item.detail)
    };
    let hwnd = HWND_VALUE.load(Relaxed) as HWND;
    if !hwnd.is_null() {
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
}

fn step_compact_tab(delta: isize) {
    let tabs: &[(PanelTab, &str)] = if settings::ui_is_wheel() {
        &WHEEL_TABS
    } else {
        &PANEL_TABS
    };
    let current = tabs
        .iter()
        .position(|(tab, _)| *tab == panel_tab())
        .unwrap_or_else(|| if delta > 0 { 0 } else { tabs.len() - 1 });
    let next = (current as isize + delta).clamp(0, tabs.len() as isize - 1) as usize;
    let tab = tabs[next].0;
    if tab != panel_tab() {
        clicked(PanelTarget::Tab(tab), false);
    }
    focus_compact_default();
    bump_selection();
    bump_screen_transition();
}

fn activate_compact_focus() {
    let items = if settings::ui_is_wheel() {
        wheel_items()
    } else {
        compact_items()
    };
    if items.is_empty() {
        return;
    }
    let index = compact_focus_index(&items);
    let item = items[index].clone();
    if !item.enabled {
        set_status("当前项目不可用");
        return;
    }
    sync_compact_focus(item.target);
    let card = matches!(
        item.target,
        PanelTarget::Outfit(_)
            | PanelTarget::PlayerOutfit(_)
            | PanelTarget::Model(_)
            | PanelTarget::Profile(_)
    );
    clicked(item.target, card && compact_item_is_selected(item.target));
}

fn queue_panel_nav_event(event: PanelNavEvent) {
    let hwnd = HWND_VALUE.load(Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    if let Ok(mut events) = PANEL_NAV_EVENTS.lock() {
        if events.len() >= 16 {
            events.clear();
        }
        events.push_back(event);
    }
    unsafe {
        PostMessageW(hwnd, WM_APP_PANEL_NAV, 0, 0);
    }
}

fn drain_panel_nav_events() {
    if !OPEN.load(Relaxed) {
        PANEL_NAV_EVENTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        return;
    }
    let events: Vec<PanelNavEvent> = PANEL_NAV_EVENTS
        .lock()
        .map(|mut events| events.drain(..).collect())
        .unwrap_or_default();
    for event in events {
        apply_panel_nav_event(event);
    }
}

fn apply_panel_nav_event(event: PanelNavEvent) {
    if settings::ui_is_wheel() {
        match event {
            PanelNavEvent::Up | PanelNavEvent::Left => {
                move_compact_focus(-1);
                return;
            }
            PanelNavEvent::Down | PanelNavEvent::Right => {
                move_compact_focus(1);
                return;
            }
            PanelNavEvent::Confirm => {
                activate_compact_focus();
                return;
            }
            PanelNavEvent::Cancel => {
                if WHEEL_ROOT.load(Relaxed) {
                    set_open(false);
                } else {
                    return_to_wheel_root();
                }
                return;
            }
            PanelNavEvent::ToggleLanguage => {
                toggle_panel_language();
                return;
            }
            PanelNavEvent::ToggleFavorite => {
                toggle_favorite_for_current_outfit();
                return;
            }
        }
    }
    match event {
        PanelNavEvent::Up => move_compact_focus(-1),
        PanelNavEvent::Down => move_compact_focus(1),
        PanelNavEvent::Left => step_compact_tab(-1),
        PanelNavEvent::Right => step_compact_tab(1),
        PanelNavEvent::Confirm => activate_compact_focus(),
        PanelNavEvent::Cancel => set_open(false),
        PanelNavEvent::ToggleLanguage => toggle_panel_language(),
        PanelNavEvent::ToggleFavorite => toggle_favorite_for_current_outfit(),
    }
}

fn toggle_panel_language() {
    if settings::toggle_ui_language() {
        set_status(if settings::ui_is_english() {
            "Language set to English"
        } else {
            "界面语言已切换为中文"
        });
    } else {
        set_status(if settings::ui_is_english() {
            "Could not save the language setting"
        } else {
            "语言设置保存失败"
        });
    }
}

fn toggle_favorite_for_current_outfit() {
    if !matches!(panel_tab(), PanelTab::Wardrobe | PanelTab::Mix) {
        set_status("请先在服装或混搭页选择服装");
        return;
    }
    let Some(slot) = visible_outfit_selection() else {
        set_status("当前没有可收藏的服装");
        return;
    };
    match settings::toggle_favorite_outfit(slot) {
        Some(favorite) => {
            if active_wardrobe_filter() == WardrobeFilter::Favorites && !favorite {
                let first = displayed_wardrobe_slots().into_iter().next();
                SELECTED_SLOT.store(first.unwrap_or(0) as isize, Relaxed);
                show_page(0);
            }
            bump_selection();
            set_status(format!(
                "{} {}",
                if favorite {
                    "已收藏"
                } else {
                    "已取消收藏"
                },
                entry_label(slot)
            ));
        }
        None => set_status("收藏状态保存失败，原收藏保持不变"),
    }
}

const fn photo_card(i: usize) -> (PanelAction, &'static str, &'static str, &'static str) {
    let (id, title, detail) = photos::SLOTS[i];
    (PanelAction::SelectPhoto(i), id, title, detail)
}

type ModelCard = (PanelAction, &'static str, &'static str, &'static str);
const BUILTIN_CARDS: [ModelCard; 4] = [
    (PanelAction::SelectMandy, "mandy", "Mandy", "美化主角"),
    (PanelAction::SelectLucia, "lucia", "原版露西亚", "恢复原生"),
    (PanelAction::SelectVicki, "vicki", "Vicki", "特殊角色"),
    (
        PanelAction::SelectBailey,
        "bailey",
        "Bailey",
        "Moore · 特殊角色",
    ),
];

const PROTAGONIST_CARDS: [ModelCard; BUILTIN_CARDS.len() + photos::SLOTS.len()] = {
    let mut cards = [BUILTIN_CARDS[0]; BUILTIN_CARDS.len() + photos::SLOTS.len()];
    let mut i = 0;
    while i < cards.len() {
        cards[i] = if i < BUILTIN_CARDS.len() {
            BUILTIN_CARDS[i]
        } else {
            photo_card(i - BUILTIN_CARDS.len())
        };
        i += 1;
    }
    cards
};

fn panel_tab() -> PanelTab {
    match PANEL_TAB.load(Relaxed) {
        2 => PanelTab::Protagonist,
        3 => PanelTab::PlayerOutfits,
        4 => PanelTab::Profiles,
        5 => PanelTab::Mix,
        6 => PanelTab::Settings,
        _ => PanelTab::Wardrobe,
    }
}

fn compact_section() -> CompactSection {
    let section = CompactSection::from_code(COMPACT_SECTION.load(Relaxed));
    if section.tab() == panel_tab() {
        section
    } else {
        CompactSection::root_for_tab(panel_tab())
    }
}

const fn compact_section_label(section: CompactSection) -> &'static str {
    match section {
        CompactSection::WardrobeRoot => "服装分类",
        CompactSection::WardrobeNative => "原版套装",
        CompactSection::WardrobeCatalog => "精选服装",
        CompactSection::WardrobeFavorites => "我的收藏",
        CompactSection::WardrobeRecent => "最近使用",
        CompactSection::WardrobeActions => "服装操作",
        CompactSection::MixRoot => "组件混搭",
        CompactSection::MixParts => "选择替换部位",
        CompactSection::MixCatalog => "可混搭服装",
        CompactSection::MixActions => "穿戴与操作",
        CompactSection::ModelsRoot => "模型分类",
        CompactSection::ModelsBuiltin => "内置模型",
        CompactSection::ModelsCustom01 => "自定义模型 1–10",
        CompactSection::ModelsCustom11 => "自定义模型 11–20",
        CompactSection::ModelsCustom21 => "自定义模型 21–30",
        CompactSection::ModelsManage => "应用与槽位管理",
        CompactSection::ModelsMaintenance => "恢复与诊断",
        CompactSection::OutfitsRoot => "我的套装",
        CompactSection::OutfitsSlots => "套装槽位",
        CompactSection::OutfitsActions => "套装与配置操作",
        CompactSection::ProfilesRoot => "角色档案",
        CompactSection::ProfilesList => "档案列表",
        CompactSection::ProfilesActions => "档案操作",
        CompactSection::SettingsRoot => "界面设置",
        CompactSection::ModelsSaveTarget => "选择保存槽位",
    }
}

fn set_compact_section(section: CompactSection) {
    clear_photo_action_guards();
    COMPACT_SECTION.store(section as u8, Relaxed);
    COMPACT_FOCUS.store(0, Relaxed);
    reset_interaction_context();
    match section {
        CompactSection::WardrobeNative | CompactSection::WardrobeCatalog => {
            WARDROBE_FILTER.store(WardrobeFilter::All as u8, Relaxed);
            PAGE.store(0, Relaxed);
        }
        CompactSection::WardrobeFavorites => {
            WARDROBE_FILTER.store(WardrobeFilter::Favorites as u8, Relaxed);
            PAGE.store(0, Relaxed);
        }
        CompactSection::WardrobeRecent => {
            WARDROBE_FILTER.store(WardrobeFilter::Recent as u8, Relaxed);
            PAGE.store(0, Relaxed);
        }
        CompactSection::MixCatalog => PAGE.store(0, Relaxed),
        _ => {}
    }
    focus_compact_default();
    bump_selection();
}

fn set_panel_tab(tab: PanelTab) {
    reset_interaction_context();
    clear_photo_action_guards();
    *CONFIG_IMPORT_ARMED
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    *PROFILE_IMPORT_PREVIEW
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    PANEL_TAB.store(tab as u8, Relaxed);
    COMPACT_SECTION.store(CompactSection::root_for_tab(tab) as u8, Relaxed);
    WHEEL_REMAINDER.store(0, Relaxed);
    if tab == PanelTab::Settings {
        focus_compact_default();
        bump_selection();
        bump_screen_transition();
        return;
    }
    let display = displayed_panel_slots();
    let selected = selected_slot();
    let selected = if display.contains(&selected) {
        selected
    } else if tab == PanelTab::Mix {
        LAST_APPLIED_GUEST
            .load(Relaxed)
            .try_into()
            .ok()
            .filter(|slot: &usize| display.contains(slot))
            .or_else(|| display.first().copied())
            .unwrap_or(settings::NATIVE_PRESET_SLOTS)
    } else {
        display.first().copied().unwrap_or(0)
    };
    SELECTED_SLOT.store(selected as isize, Relaxed);
    focus_wardrobe_slot(selected);
    bump_selection();
    bump_screen_transition();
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
        SELECTED_PROTAGONIST.store(PROTAGONIST_CARDS[position].0.code(), Relaxed);
    }
}

pub(crate) fn selected_protagonist_action() -> Option<PanelAction> {
    PanelAction::from_code(SELECTED_PROTAGONIST.load(Relaxed)).filter(|action| {
        protagonist_cards_on_page(protagonist_page())
            .iter()
            .any(|card| card.0 == *action)
    })
}

pub(crate) fn is_protagonist_tab() -> bool {
    panel_tab() == PanelTab::Protagonist
}

pub(crate) fn is_player_outfits_tab() -> bool {
    panel_tab() == PanelTab::PlayerOutfits
}

pub(crate) fn is_profiles_tab() -> bool {
    panel_tab() == PanelTab::Profiles
}

pub(crate) fn is_mix_tab() -> bool {
    panel_tab() == PanelTab::Mix
}

#[allow(clippy::unnecessary_min_or_max)] // Keep the clamp correct if more protagonist cards are added.
fn protagonist_page() -> usize {
    (PROTAGONIST_PAGE.load(Relaxed) as usize).min(PROTAGONIST_PAGES - 1)
}

#[allow(clippy::unnecessary_min_or_max)] // Callers may pass an unclamped future page index.
fn protagonist_cards_on_page(page: usize) -> &'static [ModelCard] {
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

fn bump_screen_transition() {
    *SCREEN_TRANSITION_AT
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

fn transition_progress(started: Option<Instant>, duration: Duration) -> u8 {
    let Some(started) = started else {
        return u8::MAX;
    };
    let elapsed = started.elapsed();
    if elapsed >= duration {
        return u8::MAX;
    }
    let eased = ease_out_cubic(elapsed.as_secs_f32() / duration.as_secs_f32());
    (48.0 + 207.0 * eased) as u8
}

fn selection_transition() -> u8 {
    transition_progress(
        *SELECTION_AT.lock().unwrap_or_else(|e| e.into_inner()),
        SCREEN_TRANSITION,
    )
}

fn screen_transition() -> u8 {
    transition_progress(
        *SCREEN_TRANSITION_AT
            .lock()
            .unwrap_or_else(|e| e.into_inner()),
        SCREEN_TRANSITION,
    )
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
    if panel_tab() != PanelTab::Mix {
        return ClothingPart::Whole;
    }
    ClothingPart::from_code(SELECTED_PART.load(Relaxed))
}

pub fn is_guest_slot(index: usize) -> bool {
    (settings::NATIVE_PRESET_SLOTS..PANEL_SLOTS).contains(&index)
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
        .unwrap_or_else(|| {
            if settings::is_native_slot(wardrobe) {
                wardrobe
            } else {
                0
            }
        })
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

fn active_wardrobe_filter() -> WardrobeFilter {
    match WARDROBE_FILTER.load(Relaxed) {
        1 => WardrobeFilter::Favorites,
        2 => WardrobeFilter::Recent,
        _ => WardrobeFilter::All,
    }
}

/// Resolve the filtered card order once for drawing, hit-testing and resource prefetch.
fn displayed_wardrobe_slots_for(
    filter: WardrobeFilter,
    favorites: &[usize],
    recent: &[usize],
) -> Vec<usize> {
    match filter {
        WardrobeFilter::All => (0..PANEL_SLOTS).collect(),
        WardrobeFilter::Favorites => {
            let mut slots = Vec::new();
            for &slot in favorites {
                if slot < PANEL_SLOTS && !slots.contains(&slot) {
                    slots.push(slot);
                }
            }
            slots
        }
        WardrobeFilter::Recent => {
            let mut slots = Vec::new();
            for &slot in recent {
                if slot < PANEL_SLOTS && !slots.contains(&slot) {
                    slots.push(slot);
                }
            }
            slots
        }
    }
}

fn displayed_wardrobe_slots() -> Vec<usize> {
    displayed_wardrobe_slots_for(
        active_wardrobe_filter(),
        &settings::favorite_outfit_slots(),
        &settings::recent_outfit_slots(),
    )
}

fn displayed_mix_slots() -> Vec<usize> {
    (settings::NATIVE_PRESET_SLOTS..PANEL_SLOTS).collect()
}

fn displayed_panel_slots() -> Vec<usize> {
    if is_mix_tab() {
        displayed_mix_slots()
    } else {
        displayed_wardrobe_slots()
    }
}

pub(crate) fn visible_wardrobe_slots() -> Vec<usize> {
    let slots = displayed_panel_slots();
    let first = page() * PAGE_SLOTS;
    slots.into_iter().skip(first).take(PAGE_SLOTS).collect()
}

fn browsable_wardrobe_slots_for(wheel_mode: bool) -> Vec<usize> {
    let slots = displayed_panel_slots();
    if wheel_mode {
        slots
    } else {
        let first = page() * PAGE_SLOTS;
        slots.into_iter().skip(first).take(PAGE_SLOTS).collect()
    }
}

fn browsable_wardrobe_slots() -> Vec<usize> {
    browsable_wardrobe_slots_for(settings::ui_is_wheel())
}

fn wardrobe_pages() -> usize {
    displayed_panel_slots().len().div_ceil(PAGE_SLOTS).max(1)
}

fn page() -> usize {
    (PAGE.load(Relaxed).max(0) as usize).min(wardrobe_pages() - 1)
}

fn show_page(page: usize) {
    PAGE.store(page.min(wardrobe_pages() - 1) as isize, Relaxed);
}

fn focus_wardrobe_slot(slot: usize) {
    let display = displayed_panel_slots();
    let page = display
        .iter()
        .position(|&candidate| candidate == slot)
        .map_or(0, |position| position / PAGE_SLOTS);
    show_page(page);
}

fn select_wardrobe_filter(filter: WardrobeFilter) {
    WARDROBE_FILTER.store(filter as u8, Relaxed);
    PAGE.store(0, Relaxed);
    let first = displayed_wardrobe_slots().into_iter().next();
    SELECTED_SLOT.store(first.unwrap_or(0) as isize, Relaxed);
    WHEEL_REMAINDER.store(0, Relaxed);
    bump_selection();
}

fn wardrobe_filter_rect(index: usize) -> RECT {
    rect(36, 304 + index as i32 * 24, 128, 22)
}

fn favorite_selected_rect() -> RECT {
    rect(36, 376, 128, 22)
}

fn wardrobe_filter_at(x: i32, y: i32) -> Option<WardrobeFilter> {
    [
        WardrobeFilter::All,
        WardrobeFilter::Favorites,
        WardrobeFilter::Recent,
    ]
    .into_iter()
    .find_map(|filter| hit_rect(wardrobe_filter_rect(filter as usize), x, y).then_some(filter))
}

pub fn take_action() -> Option<(PanelAction, usize)> {
    ACTION.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn request_action(action: PanelAction, slot: Option<usize>) -> bool {
    let mut pending = ACTION.lock().unwrap_or_else(|e| e.into_inner());
    if pending.is_some() {
        drop(pending);
        set_status("上一项操作还在处理");
        return false;
    }
    *pending = Some((action, slot.unwrap_or_else(selected_slot)));
    true
}

pub fn set_status(text: impl Into<String>) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
    redraw();
}

fn photo_action_armed(state: &Mutex<Option<(usize, Instant)>>, slot: usize) -> bool {
    let guard = state.lock().unwrap_or_else(|e| e.into_inner());
    guard.is_some_and(|(armed_slot, until)| armed_slot == slot && Instant::now() <= until)
}

/// Returns true only when this click confirms a still-valid previous click for the same slot.
fn arm_photo_action(state: &Mutex<Option<(usize, Instant)>>, slot: usize) -> bool {
    let now = Instant::now();
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some_and(|(armed_slot, until)| armed_slot == slot && now <= until) {
        *guard = None;
        true
    } else {
        *guard = Some((slot, now + PHOTO_CONFIRM_WINDOW));
        false
    }
}

fn clear_photo_action_guards() {
    *PHOTO_OVERWRITE_ARMED
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    *PHOTO_DELETE_ARMED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn expire_photo_action_guards() -> bool {
    let now = Instant::now();
    let mut changed = false;
    for state in [&PHOTO_OVERWRITE_ARMED, &PHOTO_DELETE_ARMED] {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some_and(|(_, until)| now > until) {
            *guard = None;
            changed = true;
        }
    }
    changed
}

fn panel_dimensions() -> (i32, i32) {
    if settings::ui_is_wheel() {
        wheel_screen_dimensions()
    } else {
        (COMPACT_WIDTH, COMPACT_HEIGHT)
    }
}

fn panel_corner_radius(_width: i32, _height: i32) -> i32 {
    if settings::ui_is_wheel() {
        0
    } else {
        20
    }
}

fn panel_open_alpha() -> u8 {
    if settings::ui_is_wheel() {
        WHEEL_WINDOW_ALPHA
    } else {
        PANEL_OPEN_ALPHA
    }
}

fn panel_layered_mode(wheel: bool) -> (u32, u32) {
    if wheel {
        (WHEEL_KEY_COLOR, LWA_ALPHA | LWA_COLORKEY)
    } else {
        (0, LWA_ALPHA)
    }
}

unsafe fn apply_panel_layered_attributes(hwnd: HWND, alpha: u8) {
    let (key, flags) = panel_layered_mode(settings::ui_is_wheel());
    unsafe { SetLayeredWindowAttributes(hwnd, key, alpha, flags) };
}

fn panel_origin() -> (i32, i32) {
    let (width, height) = panel_dimensions();
    unsafe {
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        if settings::ui_is_wheel() {
            (
                (screen_w - width).max(0) / 2,
                (screen_h - height).max(0) / 2,
            )
        } else {
            (
                (screen_w - width - COMPACT_PANEL_MARGIN).max(0),
                COMPACT_PANEL_MARGIN,
            )
        }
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

fn progress_origin() -> (i32, i32) {
    unsafe {
        (
            (GetSystemMetrics(SM_CXSCREEN) - PROGRESS_WIDTH).max(0) / 2,
            PROGRESS_TOP,
        )
    }
}

fn present_progress_window(show_if_hidden: bool) {
    let hwnd = PROGRESS_HWND.load(Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    let (x, y) = progress_origin();
    unsafe {
        if show_if_hidden {
            set_rounded_region(hwnd, PROGRESS_WIDTH, PROGRESS_HEIGHT, 18);
            SetLayeredWindowAttributes(hwnd, 0, 248, LWA_ALPHA);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                PROGRESS_WIDTH,
                PROGRESS_HEIGHT,
                SWP_NOACTIVATE,
            );
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

/// Start a new non-modal loading indicator at the top centre of the screen. The caller updates
/// it only at real work boundaries instead of projecting an invented elapsed-time percentage.
pub fn begin_progress(text: impl Into<String>) {
    let now = Instant::now();
    let show = {
        let mut state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        let show = state.until.is_none_or(|until| now >= until);
        state.text = text.into();
        state.percent = 1;
        state.until = Some(now + PROGRESS_IDLE_TIMEOUT);
        show
    };
    present_progress_window(show);
}

/// Advance the current indicator. Progress never moves backwards inside one operation, so a
/// retry that re-enters an earlier helper cannot make the bar jump from 80% back to 20%.
pub fn update_progress(percent: u8, text: impl Into<String>) {
    let now = Instant::now();
    let show = {
        let mut state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        let show = state.until.is_none_or(|until| now >= until);
        let next = percent.min(99);
        if show || state.percent >= 100 || next >= state.percent {
            state.percent = next;
            state.text = text.into();
        }
        state.until = Some(now + PROGRESS_IDLE_TIMEOUT);
        show
    };
    present_progress_window(show);
}

pub fn finish_progress(text: impl Into<String>) {
    let now = Instant::now();
    let show = {
        let mut state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        let show = state.until.is_none_or(|until| now >= until);
        state.text = text.into();
        state.percent = 100;
        state.until = Some(now + PROGRESS_DONE_HOLD);
        show
    };
    present_progress_window(show);
}

pub fn cancel_progress() {
    let was_active = {
        let mut state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        let active = state.until.take().is_some();
        state.text.clear();
        state.percent = 0;
        active
    };
    if was_active {
        let hwnd = PROGRESS_HWND.load(Relaxed) as HWND;
        if !hwnd.is_null() {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
    }
}

pub fn progress_loading() -> bool {
    let now = Instant::now();
    let state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    state.until.is_some_and(|until| now < until) && state.percent < 100
}

/// Update only the progress operation whose current label contains `owner`. Background game
/// echoes must not replace the label or percentage of a newer panel/model transaction.
pub fn update_progress_for(owner: &str, percent: u8, text: impl Into<String>) {
    let now = Instant::now();
    let show = {
        let mut state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        let active = state.until.is_some_and(|until| now < until)
            && state.percent < 100
            && state.text.contains(owner);
        if !active {
            return;
        }
        let next = percent.clamp(state.percent, 99);
        state.percent = next;
        state.text = text.into();
        state.until = Some(now + PROGRESS_IDLE_TIMEOUT);
        false
    };
    present_progress_window(show);
}

pub fn finish_progress_for(owner: &str, text: impl Into<String>) {
    let now = Instant::now();
    {
        let mut state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        let active = state.until.is_some_and(|until| now < until)
            && state.percent < 100
            && state.text.contains(owner);
        if !active {
            return;
        }
        state.text = text.into();
        state.percent = 100;
        state.until = Some(now + PROGRESS_DONE_HOLD);
    }
    present_progress_window(false);
}

fn expire_progress() {
    let now = Instant::now();
    let expired = {
        let mut state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        if state.until.is_some_and(|until| now >= until) {
            state.until = None;
            state.percent = 0;
            state.text.clear();
            true
        } else {
            false
        }
    };
    if expired {
        let hwnd = PROGRESS_HWND.load(Relaxed) as HWND;
        if !hwnd.is_null() {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
    }
}

pub fn set_open(open: bool) {
    let was_open = OPEN.swap(open, Relaxed);
    if was_open == open {
        return;
    }
    HOOK_SYNC_DONE.store(false, Relaxed);
    HOOK_FAILURE_LOGGED.store(false, Relaxed);
    *HOOK_SYNC_RETRY_AFTER
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    reset_interaction_context();
    *CONFIG_IMPORT_ARMED
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    clear_photo_action_guards();
    WHEEL_REMAINDER.store(0, Relaxed);
    if open {
        bump_screen_transition();
    }
    HOOK_LEFT_HELD.store(false, Relaxed);
    POINTER_INSIDE.store(false, Relaxed);
    *PANEL_KEY_BINDINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    LANGUAGE_KEY_DOWN.store(false, Relaxed);
    FAVORITE_KEY_DOWN.store(false, Relaxed);
    PANEL_NAV_EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    *GAMEPAD_NAV_REPEAT_AT
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    GAMEPAD_NAV_MASK.store(0, Relaxed);
    GAMEPAD_PANEL_RELEASE_WAIT.store(false, Relaxed);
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
        SELECTED_PLAYER_OUTFIT.store(-1, Relaxed);
        SELECTED_PROFILE.store(current_profile_index().unwrap_or(0) as u8, Relaxed);
        focus_panel_context();
        let _ = panel_bindings();
        *SELECTION_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let selected =
            preferred_open_slot(LAST_APPLIED_GUEST.load(Relaxed), settings::wardrobe_slot());
        let display = displayed_panel_slots();
        let selected = display
            .iter()
            .copied()
            .find(|&slot| slot == selected)
            .or_else(|| display.first().copied())
            .unwrap_or(0);
        SELECTED_SLOT.store(selected as isize, Relaxed);
        focus_wardrobe_slot(selected);
        COMPACT_SECTION.store(CompactSection::root_for_tab(panel_tab()) as u8, Relaxed);
        WHEEL_ROOT.store(true, Relaxed);
        if settings::ui_is_wheel() {
            focus_wheel_root();
        } else {
            focus_compact_default();
        }
        let foreground = unsafe { GetForegroundWindow() };
        PREVIOUS_FOREGROUND.store(foreground as isize, Relaxed);
        *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = String::new();
        crate::log("preset panel: opened with =");
        crate::log("preset panel: publishing modal input lock");
        crate::wears::set_panel_input_blocked(true);
        crate::log("preset panel: modal input command published");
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
            let (panel_width, panel_height) = panel_dimensions();
            set_rounded_region(
                hwnd,
                panel_width,
                panel_height,
                panel_corner_radius(panel_width, panel_height),
            );
            let (x, y) = panel_origin();
            apply_panel_layered_attributes(hwnd, 0);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                panel_width,
                panel_height,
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
            crate::log("preset panel: painting opened window");
            redraw();
            crate::log("preset panel: opened window painted");
            apply_panel_layered_attributes(hwnd, panel_open_alpha());
            SetForegroundWindow(hwnd);
        } else {
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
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
    if !is_open() && !crate::wears::panel_can_open() {
        return;
    }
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
    if STARTED
        .compare_exchange(false, true, Relaxed, Relaxed)
        .is_err()
    {
        return;
    }
    let now = Instant::now();
    let mut retry_after = START_RETRY_AFTER.lock().unwrap_or_else(|e| e.into_inner());
    if retry_after.is_some_and(|deadline| now < deadline) {
        STARTED.store(false, Relaxed);
        return;
    }
    *retry_after = Some(now + Duration::from_secs(3));
    drop(retry_after);

    if let Err(error) = std::thread::Builder::new()
        .name("mandy-panel".into())
        .spawn(run_window)
    {
        STARTED.store(false, Relaxed);
        crate::log(&format!("preset panel: UI thread could not start: {error}"));
    }
}

fn run_window() {
    HOOK_OWNER_THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
    let class = wide("MandyLovePresetPanel");
    let title = wide("Mandy's Character Studio");
    let toast_class = wide("MandyLoveOutfitToast");
    let progress_class = wide("MandyLoveLoadProgress");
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
    let progress_wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(progress_window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: progress_class.as_ptr(),
    };
    unsafe {
        RegisterClassW(&wc);
        RegisterClassW(&toast_wc);
        RegisterClassW(&progress_wc);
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
        let progress = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            progress_class.as_ptr(),
            wide("加载进度").as_ptr(),
            WS_POPUP,
            (screen_w - PROGRESS_WIDTH).max(0) / 2,
            PROGRESS_TOP,
            PROGRESS_WIDTH,
            PROGRESS_HEIGHT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if !progress.is_null() {
            PROGRESS_HWND.store(progress as isize, Relaxed);
            set_rounded_region(progress, PROGRESS_WIDTH, PROGRESS_HEIGHT, 18);
            SetLayeredWindowAttributes(progress, 0, 248, LWA_ALPHA);
            SetTimer(progress, PROGRESS_TIMER_ID, PANEL_POLL_MS, None);
            ShowWindow(progress, SW_HIDE);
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
            let toast = TOAST_HWND.swap(0, Relaxed) as HWND;
            if !toast.is_null() {
                DestroyWindow(toast);
            }
            let progress = PROGRESS_HWND.swap(0, Relaxed) as HWND;
            if !progress.is_null() {
                DestroyWindow(progress);
            }
            HOOK_OWNER_THREAD.store(0, Relaxed);
            STARTED.store(false, Relaxed);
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
        HOOK_SYNC_DONE.store(false, Relaxed);
        STARTED.store(false, Relaxed);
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

unsafe fn paint_progress(hwnd: HWND) {
    let (frame, hdc) = unsafe { BufferedPaint::begin(hwnd, PROGRESS_WIDTH, PROGRESS_HEIGHT) };
    let title_font = unsafe { make_font(16, FW_SEMIBOLD) };
    let percent_font = unsafe { make_font(18, FW_SEMIBOLD) };
    let (text, percent) = {
        let state = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        (state.text.clone(), state.percent.min(100))
    };
    unsafe {
        let rect = RECT {
            left: 0,
            top: 0,
            right: PROGRESS_WIDTH,
            bottom: PROGRESS_HEIGHT,
        };
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        round_rect_colored(hdc, rect, 16, rgb(28, 23, 36), GOLD_DIM, 2);
        text_in_rect(
            hdc,
            RECT {
                left: 24,
                top: 8,
                right: PROGRESS_WIDTH - 106,
                bottom: 38,
            },
            &text,
            title_font,
            GOLD_BRIGHT,
            false,
        );
        text_in_rect(
            hdc,
            RECT {
                left: PROGRESS_WIDTH - 102,
                top: 7,
                right: PROGRESS_WIDTH - 22,
                bottom: 39,
            },
            &format!("{percent}%"),
            percent_font,
            TEXT,
            true,
        );
        let track = RECT {
            left: 24,
            top: 45,
            right: PROGRESS_WIDTH - 24,
            bottom: 59,
        };
        round_rect_colored(hdc, track, 7, rgb(14, 12, 20), BORDER, 1);
        if percent > 0 {
            let width = (((track.right - track.left) as i64 * i64::from(percent)) / 100) as i32;
            let fill = RECT {
                left: track.left,
                top: track.top,
                right: (track.left + width.max(8)).min(track.right),
                bottom: track.bottom,
            };
            round_rect_colored(
                hdc,
                fill,
                7,
                if percent == 100 { SUCCESS } else { GOLD },
                NO_BORDER,
                1,
            );
        }
        DeleteObject(title_font);
        DeleteObject(percent_font);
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

unsafe extern "system" fn progress_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            unsafe { paint_progress(hwnd) };
            0
        }
        WM_ERASEBKGND => 1,
        WM_TIMER if wparam == PROGRESS_TIMER_ID => {
            expire_progress();
            0
        }
        WM_DESTROY => {
            PROGRESS_HWND.store(0, Relaxed);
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
    if previous.target != current.target {
        return false;
    }
    let Some(elapsed) = current.down_at.checked_duration_since(previous.down_at) else {
        return false;
    };
    elapsed <= interval && nearby(previous, current, (halo_x.max(1) / 2, halo_y.max(1) / 2))
}

fn nearby(a: PanelClick, b: PanelClick, (x, y): (i32, i32)) -> bool {
    a.x.abs_diff(b.x) <= x.max(0) as u32 && a.y.abs_diff(b.y) <= y.max(0) as u32
}

fn install_input_hooks() -> bool {
    let mut module = std::ptr::null_mut();
    let got_module = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            mouse_hook_proc as *const () as *const u16,
            &mut module,
        )
    } != 0;
    if !got_module {
        if !HOOK_FAILURE_LOGGED.swap(true, Relaxed) {
            crate::log(&format!(
                "preset panel: could not locate the UI module for input hooks (error {})",
                unsafe { GetLastError() }
            ));
        }
        return false;
    }
    let mut mouse_error = None;
    let mut keyboard_error = None;
    if MOUSE_HOOK.load(Relaxed) == 0 {
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), module, 0) };
        if hook.is_null() {
            mouse_error = Some(unsafe { GetLastError() });
        } else {
            MOUSE_HOOK.store(hook as isize, Relaxed);
        }
    }
    if KEYBOARD_HOOK.load(Relaxed) == 0 {
        let hook =
            unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), module, 0) };
        if hook.is_null() {
            keyboard_error = Some(unsafe { GetLastError() });
        } else {
            KEYBOARD_HOOK.store(hook as isize, Relaxed);
        }
    }
    let complete = MOUSE_HOOK.load(Relaxed) != 0 && KEYBOARD_HOOK.load(Relaxed) != 0;
    if complete {
        HOOK_FAILURE_LOGGED.store(false, Relaxed);
        crate::log("preset panel: modal input guard installed");
    } else if !HOOK_FAILURE_LOGGED.swap(true, Relaxed) {
        crate::log(&format!(
            "preset panel: input guard incomplete; mouse error={mouse_error:?}, keyboard error={keyboard_error:?}"
        ));
    }
    complete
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
        let complete = MOUSE_HOOK.load(Relaxed) != 0 && KEYBOARD_HOOK.load(Relaxed) != 0;
        if HOOK_SYNC_DONE.load(Relaxed) && complete {
            return;
        }
        let now = Instant::now();
        let mut retry_after = HOOK_SYNC_RETRY_AFTER
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if retry_after.is_some_and(|deadline| now < deadline) {
            return;
        }
        *retry_after = Some(now + Duration::from_secs(1));
        drop(retry_after);

        let installed = install_input_hooks();
        HOOK_SYNC_DONE.store(installed, Relaxed);
        if installed {
            *HOOK_SYNC_RETRY_AFTER
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = None;
        }
    } else {
        HOOK_SYNC_DONE.store(true, Relaxed);
        HOOK_FAILURE_LOGGED.store(false, Relaxed);
        *HOOK_SYNC_RETRY_AFTER
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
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

fn queue_panel_mouse_event(kind: PanelMouseKind, x: i32, y: i32) {
    let hwnd = HWND_VALUE.load(Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    if let Ok(mut events) = PANEL_MOUSE_EVENTS.lock() {
        let wake = events.is_empty();
        let at = Instant::now();
        if events.len() >= 128 {
            // A dropped press or drag must never turn another release into an apply.
            events.clear();
            events.push_back(PanelMouseEvent {
                kind: PanelMouseKind::Cancel,
                x,
                y,
                at,
            });
        }
        events.push_back(PanelMouseEvent { kind, x, y, at });
        if wake && unsafe { PostMessageW(hwnd, WM_APP_PANEL_MOUSE, 0, 0) } == 0 {
            events.clear();
            reset_click_sequence();
        }
    }
}

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0
        && should_block_panel_input(OPEN.load(Relaxed), foreground_is_this_process())
        && lparam != 0
    {
        let event = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        match wparam as u32 {
            WM_LBUTTONDOWN => {
                HOOK_LEFT_HELD.store(true, Relaxed);
                queue_panel_mouse_event(PanelMouseKind::Down, event.pt.x, event.pt.y);
            }
            WM_LBUTTONUP => {
                HOOK_LEFT_HELD.store(false, Relaxed);
                queue_panel_mouse_event(PanelMouseKind::Up, event.pt.x, event.pt.y);
            }
            WM_MOUSEWHEEL => queue_panel_mouse_event(
                PanelMouseKind::Wheel(wheel_delta(event.mouseData as usize)),
                event.pt.x,
                event.pt.y,
            ),
            // Swallowing movement freezes the Windows cursor too. Let the pointer move normally;
            // the panel is foreground and the game-side control lock (with corrected lower-case
            // hashes) suppresses camera look while buttons and wheel remain intercepted here.
            WM_MOUSEMOVE => {
                if HOOK_LEFT_HELD.load(Relaxed) {
                    queue_panel_mouse_event(PanelMouseKind::Drag, event.pt.x, event.pt.y);
                }
                return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
            }
            _ => queue_panel_mouse_event(PanelMouseKind::Cancel, event.pt.x, event.pt.y),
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
        if is_language_hotkey(key.vkCode) {
            if key_up {
                LANGUAGE_KEY_DOWN.store(false, Relaxed);
            } else if !LANGUAGE_KEY_DOWN.swap(true, Relaxed) {
                queue_panel_nav_event(PanelNavEvent::ToggleLanguage);
            }
            return 1;
        }
        let panel_key = matches!(key.vkCode, x if x == VK_ESCAPE as u32 || x == VK_OEM_PLUS as u32);
        let navigation = panel_bindings().event_for_key(key.vkCode);
        if navigation.is_some() {
            if !key_up {
                if let Some(event) = navigation {
                    queue_panel_nav_event(event);
                }
            }
            return 1;
        }
        if is_favorite_hotkey(key.vkCode) {
            if key_up {
                FAVORITE_KEY_DOWN.store(false, Relaxed);
            } else if !FAVORITE_KEY_DOWN.swap(true, Relaxed) {
                queue_panel_nav_event(PanelNavEvent::ToggleFavorite);
            }
            return 1;
        }
        if !key_up && !panel_key {
            return 1;
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn reset_click_sequence() {
    MOUSE_DOWN.store(false, Relaxed);
    *PANEL_CLICKS.lock().unwrap_or_else(|e| e.into_inner()) = ClickSequence::new();
}

fn reset_interaction_context() {
    reset_click_sequence();
    PANEL_NAV_EVENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    update_motion(NO_HOVER);
}

fn wheel_delta(data: usize) -> i32 {
    ((data >> 16) as u16 as i16) as i32
}

fn wheel_steps(remainder: i32, delta: i32) -> (isize, i32) {
    let total = remainder + delta;
    (-(total / WHEEL_DELTA) as isize, total % WHEEL_DELTA)
}

fn apply_page_delta(page: usize, pages: usize, delta: isize) -> usize {
    page.saturating_add_signed(delta)
        .min(pages.saturating_sub(1))
}

fn handle_panel_mouse(hwnd: HWND, kind: PanelMouseKind, point: POINT, at: Instant) {
    if !OPEN.load(Relaxed) {
        return;
    }
    let (panel_width, panel_height) = panel_dimensions();
    let inside = (0..panel_width).contains(&point.x) && (0..panel_height).contains(&point.y);
    let click = || {
        compact_target_at(point.x, point.y).map(|target| PanelClick {
            down_at: at,
            x: point.x,
            y: point.y,
            target,
        })
    };
    let drag_tolerance = || unsafe {
        (
            GetSystemMetrics(SM_CXDRAG).max(1),
            GetSystemMetrics(SM_CYDRAG).max(1),
        )
    };
    match kind {
        PanelMouseKind::Wheel(delta) => {
            reset_click_sequence();
            if inside {
                let (step, remainder) = wheel_steps(WHEEL_REMAINDER.load(Relaxed) as i32, delta);
                WHEEL_REMAINDER.store(remainder as isize, Relaxed);
                if settings::ui_is_wheel() {
                    move_compact_focus(step);
                } else {
                    scroll_panel(step);
                }
            } else {
                WHEEL_REMAINDER.store(0, Relaxed);
            }
        }
        PanelMouseKind::Down => {
            let pressed = click();
            MOUSE_DOWN.store(pressed.is_some(), Relaxed);
            PANEL_CLICKS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .down(pressed);
        }
        PanelMouseKind::Up => {
            MOUSE_DOWN.store(false, Relaxed);
            let released = PANEL_CLICKS.lock().unwrap_or_else(|e| e.into_inner()).up(
                click(),
                Duration::from_millis(unsafe { GetDoubleClickTime() } as u64),
                unsafe {
                    (
                        GetSystemMetrics(SM_CXDOUBLECLK),
                        GetSystemMetrics(SM_CYDOUBLECLK),
                    )
                },
                drag_tolerance(),
            );
            if let Some((target, double_click)) = released {
                clicked(target, double_click);
            }
        }
        PanelMouseKind::Drag => {
            if !MOUSE_DOWN.load(Relaxed) {
                return;
            }
            let mut sequence = PANEL_CLICKS.lock().unwrap_or_else(|e| e.into_inner());
            sequence.cancel_drag(click(), drag_tolerance());
            MOUSE_DOWN.store(sequence.press.is_some(), Relaxed);
        }
        PanelMouseKind::Cancel => reset_click_sequence(),
    }
    if OPEN.load(Relaxed) {
        set_pointer(point.x, point.y, inside);
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
}

fn cancel_pointer_input() {
    reset_interaction_context();
    HOOK_LEFT_HELD.store(false, Relaxed);
    WHEEL_REMAINDER.store(0, Relaxed);
    if let Ok(mut events) = PANEL_MOUSE_EVENTS.lock() {
        events.clear();
    }
}

fn drain_panel_mouse_events(hwnd: HWND) {
    if !OPEN.load(Relaxed) || !foreground_is_this_process() {
        cancel_pointer_input();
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
        handle_panel_mouse(hwnd, event.kind, point, event.at);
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
            if OPEN.load(Relaxed) && (MOUSE_HOOK.load(Relaxed) == 0 || !MOUSE_DOWN.load(Relaxed)) {
                let x = (lparam as u16 as i16) as i32;
                let y = ((lparam >> 16) as u16 as i16) as i32;
                if MOUSE_HOOK.load(Relaxed) == 0 && MOUSE_DOWN.load(Relaxed) {
                    handle_panel_mouse(hwnd, PanelMouseKind::Drag, POINT { x, y }, Instant::now());
                    return 0;
                }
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
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEWHEEL => {
            // The low-level hook consumes these when installed. Use the identical recognizer
            // as a fallback, and treat WM_LBUTTONDBLCLK as a press, never as an Apply.
            if OPEN.load(Relaxed) && MOUSE_HOOK.load(Relaxed) == 0 {
                let mut point = POINT {
                    x: (lparam as u16 as i16) as i32,
                    y: ((lparam >> 16) as u16 as i16) as i32,
                };
                let kind = match msg {
                    WM_LBUTTONUP => PanelMouseKind::Up,
                    WM_MOUSEWHEEL => {
                        unsafe { ScreenToClient(hwnd, &mut point) };
                        PanelMouseKind::Wheel(wheel_delta(wparam))
                    }
                    _ => PanelMouseKind::Down,
                };
                handle_panel_mouse(hwnd, kind, point, Instant::now());
                unsafe {
                    if matches!(kind, PanelMouseKind::Down) && MOUSE_DOWN.load(Relaxed) {
                        SetCapture(hwnd);
                    } else if matches!(kind, PanelMouseKind::Up) && GetCapture() == hwnd {
                        ReleaseCapture();
                    }
                }
            }
            0
        }
        WM_KEYDOWN => {
            if OPEN.load(Relaxed) {
                if is_language_hotkey(wparam as u32) {
                    if !LANGUAGE_KEY_DOWN.swap(true, Relaxed) {
                        queue_panel_nav_event(PanelNavEvent::ToggleLanguage);
                    }
                    return 0;
                }
                if let Some(event) = panel_bindings().event_for_key(wparam as u32) {
                    queue_panel_nav_event(event);
                    return 0;
                }
                if is_favorite_hotkey(wparam as u32) {
                    if !FAVORITE_KEY_DOWN.swap(true, Relaxed) {
                        queue_panel_nav_event(PanelNavEvent::ToggleFavorite);
                    }
                    return 0;
                }
            }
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
            if is_language_hotkey(wparam as u32) {
                LANGUAGE_KEY_DOWN.store(false, Relaxed);
            } else if is_favorite_hotkey(wparam as u32) {
                FAVORITE_KEY_DOWN.store(false, Relaxed);
            } else if wparam
                == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_OEM_PLUS as usize
            {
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
        WM_APP_PANEL_NAV => {
            drain_panel_nav_events();
            0
        }
        WM_ACTIVATEAPP if wparam == 0 => {
            cancel_pointer_input();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CANCELMODE => {
            cancel_pointer_input();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CAPTURECHANGED if MOUSE_DOWN.load(Relaxed) => {
            cancel_pointer_input();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TIMER if wparam == PANEL_TIMER_ID => {
            sync_input_hooks();
            poll_panel_key();
            poll_compact_gamepad();
            if OPEN.load(Relaxed) && !foreground_is_this_process() {
                cancel_pointer_input();
            } else {
                animate_panel(hwnd);
            }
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
                let progress = PROGRESS_HWND.swap(0, Relaxed) as HWND;
                if !progress.is_null() {
                    DestroyWindow(progress);
                }
                let toast = TOAST_HWND.swap(0, Relaxed) as HWND;
                if !toast.is_null() {
                    DestroyWindow(toast);
                }
            }
            HWND_VALUE.store(0, Relaxed);
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn slot_at(x: i32, y: i32) -> Option<usize> {
    visible_wardrobe_slots()
        .into_iter()
        .enumerate()
        .find_map(|(visible, slot)| hit_rect(slot_rect(visible), x, y).then_some(slot))
}

fn rect(left: i32, top: i32, width: i32, height: i32) -> RECT {
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn hit_rect(rect: RECT, x: i32, y: i32) -> bool {
    (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y)
}

fn slot_rect(visible: usize) -> RECT {
    let col = (visible % SLOT_COLS) as i32;
    let row = (visible / SLOT_COLS) as i32;
    rect(
        SLOT_X + col * (SLOT_W + SLOT_GAP_X),
        SLOT_Y + row * (SLOT_H + SLOT_GAP_Y),
        SLOT_W,
        SLOT_H,
    )
}

const MIX_PARTS: [ClothingPart; 7] = [
    ClothingPart::Whole,
    ClothingPart::Top,
    ClothingPart::Outer,
    ClothingPart::Bottom,
    ClothingPart::Full,
    ClothingPart::Feet,
    ClothingPart::Socks,
];

fn mix_part_rect(index: usize) -> RECT {
    rect(
        CONTENT_X + index as i32 * MIX_PART_STEP,
        MIX_PART_Y,
        MIX_PART_W,
        MIX_PART_H,
    )
}

fn mix_part_at(x: i32, y: i32) -> Option<ClothingPart> {
    MIX_PARTS
        .iter()
        .enumerate()
        .find_map(|(index, &part)| hit_rect(mix_part_rect(index), x, y).then_some(part))
}

fn tab_rect(tab: PanelTab) -> RECT {
    let row = match tab {
        PanelTab::Wardrobe => 0,
        PanelTab::Protagonist => 1,
        PanelTab::PlayerOutfits => 2,
        PanelTab::Profiles => 3,
        PanelTab::Mix => 4,
        PanelTab::Settings => 5,
    };
    rect(TAB_X, TAB_Y + row * TAB_STEP, TAB_W, TAB_H)
}

fn profile_card_rect(index: usize) -> RECT {
    rect(CONTENT_X + index as i32 * 148, 132, 136, 92)
}

fn profile_button_rect(index: usize) -> RECT {
    let row = (index / 3) as i32;
    let col = (index % 3) as i32;
    rect(CONTENT_X + col * 248, 352 + row * 54, 232, 42)
}

fn profile_button_enabled(index: usize) -> bool {
    let key = selected_profile_key();
    match index {
        0 => key
            .as_deref()
            .is_some_and(|key| key == settings::current_profile_key()),
        1 | 2 | 4 => key.is_some_and(|key| crate::profiles::has_profile_file(&key)),
        3 => true,
        5 => true,
        _ => false,
    }
}

fn profile_button_target(index: usize) -> Option<PanelTarget> {
    if !profile_button_enabled(index) {
        return None;
    }
    Some(match index {
        0 => PanelTarget::ProfileSave,
        1 => PanelTarget::ProfileApply,
        2 => PanelTarget::ProfileExport,
        3 => PanelTarget::ProfileImportFile,
        4 => PanelTarget::ProfileCopyCode,
        5 => PanelTarget::ProfilePasteCode,
        _ => return None,
    })
}

fn selected_profile_index() -> usize {
    (SELECTED_PROFILE.load(Relaxed) as usize).min(crate::profiles::PROFILE_KEYS.len() - 1)
}

fn profile_key_for_index(index: usize) -> Option<String> {
    if index < 4 {
        return Some(crate::profiles::PROFILE_KEYS[index].0.to_owned());
    }
    let current = settings::current_profile_key();
    current.starts_with("custom-").then_some(current)
}

fn selected_profile_key() -> Option<String> {
    profile_key_for_index(selected_profile_index())
}

fn profile_index_for_key(key: &str) -> usize {
    if key.starts_with("custom-") {
        return 4;
    }
    crate::profiles::PROFILE_KEYS
        .iter()
        .position(|(candidate, _)| *candidate == key)
        .unwrap_or(0)
}

fn profile_display_label(key: &str) -> String {
    if let Some(slot) = key.strip_prefix("custom-") {
        return format!("自定义槽 {slot}");
    }
    crate::profiles::PROFILE_KEYS
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map_or_else(|| key.to_owned(), |(_, label)| (*label).to_owned())
}

fn current_profile_index() -> Option<usize> {
    let key = settings::current_profile_key();
    if key.starts_with("custom-") {
        return Some(4);
    }
    crate::profiles::PROFILE_KEYS
        .iter()
        .position(|(candidate, _)| *candidate == key.as_str())
}

fn language_button_rect() -> RECT {
    rect(36, 402, 128, 30)
}

fn sidebar_title_rect() -> RECT {
    rect(36, 82, 128, 24)
}

fn tab_at(x: i32, y: i32) -> Option<PanelTab> {
    PANEL_TABS
        .into_iter()
        .find_map(|(tab, _)| hit_rect(tab_rect(tab), x, y).then_some(tab))
}

fn nav_rect(tab: PanelTab, direction: PageDirection) -> RECT {
    let top = match tab {
        PanelTab::Wardrobe
        | PanelTab::PlayerOutfits
        | PanelTab::Profiles
        | PanelTab::Mix
        | PanelTab::Settings => PAGE_NAV_Y,
        PanelTab::Protagonist => MODEL_NAV_Y,
    };
    let left = match direction {
        PageDirection::Previous => 608,
        PageDirection::Next => 832,
    };
    rect(left, top, PAGE_NAV_W, PAGE_NAV_H)
}

fn page_position(tab: PanelTab) -> (usize, usize) {
    match tab {
        PanelTab::Wardrobe => (page(), wardrobe_pages()),
        PanelTab::Mix => (page(), wardrobe_pages()),
        PanelTab::Protagonist => (protagonist_page(), PROTAGONIST_PAGES),
        PanelTab::PlayerOutfits | PanelTab::Profiles | PanelTab::Settings => (0, 1),
    }
}

fn page_at(tab: PanelTab, x: i32, y: i32) -> Option<PageDirection> {
    let (current, pages) = page_position(tab);
    [PageDirection::Previous, PageDirection::Next]
        .into_iter()
        .find(|&direction| {
            hit_rect(nav_rect(tab, direction), x, y)
                && apply_page_delta(current, pages, direction.step()) != current
        })
}

fn scroll_panel(step: isize) {
    let tab = panel_tab();
    let (current, pages) = page_position(tab);
    let next = apply_page_delta(current, pages, step);
    if current == next {
        return;
    }
    reset_interaction_context();
    match tab {
        PanelTab::Wardrobe => show_page(next),
        PanelTab::Mix => show_page(next),
        PanelTab::Protagonist => PROTAGONIST_PAGE.store(next as u8, Relaxed),
        PanelTab::PlayerOutfits | PanelTab::Profiles | PanelTab::Settings => return,
    }
    if OPEN.load(Relaxed) {
        focus_compact_default();
    }
    bump_screen_transition();
    set_status(format!("第 {} / {} 页 · 单击选中", next + 1, pages));
}

const WARDROBE_BUTTONS: [(PanelAction, &str); 5] = [
    (PanelAction::Apply, "穿戴所选"),
    (PanelAction::Naked, "裸装"),
    (PanelAction::ToggleOutfit, "切换衣服"),
    (PanelAction::OpenPlayerOutfits, "我的套装"),
    (PanelAction::Close, "关闭面板"),
];

fn wardrobe_button_rect(index: usize) -> RECT {
    rect(
        CONTENT_X + index as i32 * PHOTO_BUTTON_STEP,
        ACTION_ROW_Y,
        PHOTO_BUTTON_W,
        ACTION_H,
    )
}

fn action_at(x: i32, y: i32) -> Option<PanelAction> {
    WARDROBE_BUTTONS
        .iter()
        .enumerate()
        .find_map(|(index, &(action, _))| {
            hit_rect(wardrobe_button_rect(index), x, y).then_some(action)
        })
}

const PLAYER_OUTFIT_BUTTONS: [(usize, PanelAction, &str); 3] = [
    (0, PanelAction::ApplyPlayerOutfit, "穿戴所选"),
    (1, PanelAction::SavePlayerOutfit, "保存当前穿搭"),
    (4, PanelAction::Close, "关闭面板"),
];

fn player_outfit_slot() -> Option<usize> {
    usize::try_from(SELECTED_PLAYER_OUTFIT.load(Relaxed))
        .ok()
        .filter(|slot| settings::is_player_preset_slot(*slot))
}

fn player_outfit_action(action: PanelAction) -> Option<PanelTarget> {
    if action == PanelAction::Close {
        return Some(PanelTarget::Close);
    }
    let slot = player_outfit_slot()?;
    if action == PanelAction::ApplyPlayerOutfit && !settings::user_preset_filled(slot) {
        return None;
    }
    Some(PanelTarget::WardrobeAction(action, Some(slot)))
}

const fn tab_motion(tab: PanelTab) -> isize {
    100 + tab as isize
}

const fn page_motion(tab: PanelTab, direction: PageDirection) -> isize {
    200 + (tab as isize) * 2 + direction as isize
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

fn panel_target_at(x: i32, y: i32) -> Option<PanelTarget> {
    if let Some(tab) = tab_at(x, y) {
        return Some(PanelTarget::Tab(tab));
    }
    if hit_rect(language_button_rect(), x, y) {
        return Some(PanelTarget::Language);
    }
    let tab = panel_tab();
    if tab == PanelTab::Profiles {
        if let Some(index) = (0..crate::profiles::PROFILE_KEYS.len())
            .find(|&index| hit_rect(profile_card_rect(index), x, y))
        {
            return Some(PanelTarget::Profile(index));
        }
        return (0..6)
            .find(|&index| hit_rect(profile_button_rect(index), x, y))
            .and_then(profile_button_target);
    }
    if tab == PanelTab::PlayerOutfits {
        if hit_rect(wardrobe_button_rect(2), x, y) {
            return Some(PanelTarget::ConfigExport);
        }
        if hit_rect(wardrobe_button_rect(3), x, y) && settings::has_settings_backup() {
            return Some(PanelTarget::ConfigImport);
        }
        if let Some(index) =
            (0..settings::USER_PRESET_SLOTS).find(|&index| hit_rect(slot_rect(index), x, y))
        {
            return Some(PanelTarget::PlayerOutfit(
                settings::USER_PRESET_START + index,
            ));
        }
        return PLAYER_OUTFIT_BUTTONS
            .iter()
            .find_map(|&(index, action, _)| {
                hit_rect(wardrobe_button_rect(index), x, y).then_some(action)
            })
            .and_then(player_outfit_action);
    }
    if tab == PanelTab::Wardrobe {
        if let Some(filter) = wardrobe_filter_at(x, y) {
            return Some(PanelTarget::Filter(filter));
        }
        if hit_rect(favorite_selected_rect(), x, y) && visible_outfit_selection().is_some() {
            return Some(PanelTarget::ToggleFavorite);
        }
    }
    if tab == PanelTab::Mix {
        if let Some(part) = mix_part_at(x, y) {
            return Some(PanelTarget::Part(part));
        }
    }
    if let Some(direction) = page_at(tab, x, y) {
        return Some(PanelTarget::Page(tab, direction));
    }
    if tab == PanelTab::Protagonist {
        if model_apply_at(x, y) {
            return selected_model_to_apply().map(|(action, _)| PanelTarget::ApplyModel(action));
        }
        if hit_rect(restore_original_rect(), x, y) {
            return Some(PanelTarget::WardrobeAction(
                PanelAction::RestoreOriginal,
                None,
            ));
        }
        if hit_rect(diagnostics_rect(), x, y) {
            return Some(PanelTarget::WardrobeAction(
                PanelAction::ExportDiagnostics,
                None,
            ));
        }
        if let Some(button) = photo_button(x, y) {
            return selected_photo()
                .filter(|&slot| photo_button_enabled(button, slot))
                .map(|slot| PanelTarget::PhotoButton(button, slot));
        }
        return protagonist_control_at_page(x, y, protagonist_page()).map(|action| {
            if action == PanelAction::Close {
                PanelTarget::Close
            } else {
                PanelTarget::Model(action)
            }
        });
    }
    if let Some(slot) = slot_at(x, y) {
        return Some(PanelTarget::Outfit(slot));
    }
    match action_at(x, y)? {
        PanelAction::Close => Some(PanelTarget::Close),
        PanelAction::Apply => visible_outfit_selection()
            .filter(|&slot| outfit_can_apply(slot))
            .map(|slot| PanelTarget::WardrobeAction(PanelAction::Apply, Some(slot))),
        action => Some(PanelTarget::WardrobeAction(action, None)),
    }
}

fn wheel_sector_index_at(
    layout: WheelLayout,
    x: i32,
    y: i32,
    count: usize,
    gap_degrees: f32,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let dx = (x - layout.center_x) as f32;
    let dy = (y - layout.center_y) as f32;
    let angle = dy.atan2(dx).to_degrees();
    let relative = (angle + 90.0 + 360.0) % 360.0;
    let step = 360.0 / count as f32;
    let shifted = (relative + step / 2.0) % 360.0;
    let index = (shifted / step).floor() as usize % count;
    let offset = shifted - index as f32 * step;
    if gap_degrees > 0.0 && (offset < gap_degrees / 2.0 || offset > step - gap_degrees / 2.0) {
        return None;
    }
    Some(index)
}

fn wheel_index_at_with_items(
    layout: WheelLayout,
    items: &[CompactItem],
    x: i32,
    y: i32,
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let dx = (x - layout.center_x) as f32;
    let dy = (y - layout.center_y) as f32;
    let radius = (dx * dx + dy * dy).sqrt();
    if radius < layout.ring_inner_radius as f32 || radius > layout.ring_outer_radius as f32 {
        return None;
    }
    let focus = compact_focus_index(items);
    let start = wheel_window_start(focus, items.len());
    let visible = wheel_visible_count(start, items.len());
    let sector = wheel_sector_index_at(layout, x, y, visible, WHEEL_GAP_DEGREES)?;
    items.get(start + sector).map(|_| start + sector)
}

fn wheel_target_at_with_items(
    layout: WheelLayout,
    items: &[CompactItem],
    x: i32,
    y: i32,
) -> Option<PanelTarget> {
    let dx = (x - layout.center_x) as f32;
    let dy = (y - layout.center_y) as f32;
    let radius = (dx * dx + dy * dy).sqrt();
    if radius <= layout.hub_radius as f32 {
        return (!WHEEL_ROOT.load(Relaxed)).then_some(PanelTarget::WheelRoot);
    }
    let index = wheel_index_at_with_items(layout, items, x, y)?;
    let item = items.get(index)?;
    item.enabled.then_some(item.target)
}

fn wheel_target_at_with_layout(layout: WheelLayout, x: i32, y: i32) -> Option<PanelTarget> {
    let items = wheel_items();
    wheel_target_at_with_items(layout, &items, x, y)
}

fn wheel_target_at(x: i32, y: i32) -> Option<PanelTarget> {
    wheel_target_at_with_layout(current_wheel_layout(), x, y)
}

fn compact_target_at(x: i32, y: i32) -> Option<PanelTarget> {
    if settings::ui_is_wheel() {
        return wheel_target_at(x, y);
    }
    if let Some((tab, _)) = PANEL_TABS
        .iter()
        .find(|(tab, _)| hit_rect(compact_tab_rect(*tab), x, y))
    {
        return Some(PanelTarget::Tab(*tab));
    }
    if hit_rect(compact_language_rect(), x, y) {
        return Some(PanelTarget::Language);
    }
    let items = compact_items();
    if items.is_empty() {
        return None;
    }
    let focus = compact_focus_index(&items);
    let start = compact_window_start(focus, items.len());
    (0..COMPACT_VISIBLE_ROWS)
        .find_map(|visible| {
            let index = start + visible;
            let item = items.get(index)?;
            hit_rect(compact_row_rect(visible), x, y).then_some((item.target, item.enabled))
        })
        .and_then(|(target, enabled)| enabled.then_some(target))
}

fn hover_target_at(x: i32, y: i32) -> isize {
    compact_target_at(x, y).map_or(NO_HOVER, PanelTarget::motion)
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
    if !matches!(panel_tab(), PanelTab::Wardrobe | PanelTab::Mix) {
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

fn wheel_pointer_hit(x: i32, y: i32) -> (isize, Option<usize>) {
    let layout = current_wheel_layout();
    let items = wheel_items();
    let index = wheel_index_at_with_items(layout, &items, x, y);
    let target = wheel_target_at_with_items(layout, &items, x, y);
    (target.map_or(NO_HOVER, PanelTarget::motion), index)
}

fn apply_wheel_hover_index(index: Option<usize>) -> bool {
    let Some(index) = index else {
        return false;
    };
    let current = COMPACT_FOCUS.load(Relaxed).max(0) as usize;
    if current == index {
        return false;
    }
    COMPACT_FOCUS.store(index as isize, Relaxed);
    bump_selection();
    true
}

fn set_pointer(x: i32, y: i32, inside: bool) {
    let was_inside = POINTER_INSIDE.load(Relaxed);
    let moved = POINTER_X.load(Relaxed) != x as isize
        || POINTER_Y.load(Relaxed) != y as isize
        || (!was_inside && inside);
    POINTER_X.store(x as isize, Relaxed);
    POINTER_Y.store(y as isize, Relaxed);
    POINTER_INSIDE.store(inside, Relaxed);
    let mut wheel_hover_index = None;
    let target = if OPEN.load(Relaxed) && inside {
        if settings::ui_is_wheel() {
            let (target, index) = wheel_pointer_hit(x, y);
            wheel_hover_index = index;
            target
        } else {
            hover_target_at(x, y)
        }
    } else {
        NO_HOVER
    };
    update_motion(target);
    if moved && inside && settings::ui_is_wheel() {
        apply_wheel_hover_index(wheel_hover_index);
    }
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
    let (panel_width, panel_height) = panel_dimensions();
    let inside = point.x >= 0 && point.y >= 0 && point.x < panel_width && point.y < panel_height;
    set_pointer(point.x, point.y, inside);
}

fn animate_panel(hwnd: HWND) {
    if !OPEN.load(Relaxed) {
        return;
    }
    let before_target = HOVER_TARGET.load(Relaxed);
    let before_hover = HOVER_LEVEL.load(Relaxed);
    let before_press = PRESS_LEVEL.load(Relaxed);
    let expired_photo_confirmation = expire_photo_action_guards();
    refresh_pointer_from_system(hwnd);
    let mut repaint = before_target != HOVER_TARGET.load(Relaxed)
        || before_hover != HOVER_LEVEL.load(Relaxed)
        || before_press != PRESS_LEVEL.load(Relaxed)
        || expired_photo_confirmation;
    repaint |= selection_pulse() > 0
        || selection_transition() < u8::MAX
        || screen_transition() < u8::MAX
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
        .or_else(|| hit_rect(model_close_rect(), x, y).then_some(PanelAction::Close))
}

fn model_close_rect() -> RECT {
    rect(816, MODEL_ACTION_Y, 112, ACTION_H)
}

fn restore_original_rect() -> RECT {
    rect(200, MODEL_ACTION_Y, 188, ACTION_H)
}

fn diagnostics_rect() -> RECT {
    rect(398, MODEL_ACTION_Y, 178, ACTION_H)
}

fn model_apply_rect() -> RECT {
    rect(
        MODEL_APPLY_LEFT,
        MODEL_ACTION_Y,
        MODEL_APPLY_RIGHT - MODEL_APPLY_LEFT,
        ACTION_H,
    )
}

fn model_apply_at(x: i32, y: i32) -> bool {
    hit_rect(model_apply_rect(), x, y)
}

fn applicable_model(
    selection: Option<PanelAction>,
    is_saved: impl FnOnce(usize) -> bool,
) -> Option<(PanelAction, &'static str)> {
    let action = selection?;
    let name = action.character_name()?;
    if let PanelAction::SelectPhoto(i) = action {
        if !is_saved(i) {
            return None;
        }
    }
    Some((action, name))
}

fn model_card_is_current(
    action: PanelAction,
    card_id: &str,
    current_id: &str,
    current_custom: Option<usize>,
) -> bool {
    match current_custom {
        Some(slot) => action == PanelAction::SelectPhoto(slot),
        None => card_id == current_id,
    }
}

fn selected_model_to_apply() -> Option<(PanelAction, &'static str)> {
    applicable_model(selected_protagonist_action(), |i| photos::get(i).is_some())
}

fn apply_picked_model(target: PanelAction) {
    if let Some((action, name)) = selected_model_to_apply().filter(|(action, _)| *action == target)
    {
        if !request_action(action, None) {
            return;
        }
        begin_progress(format!("正在切换为 {name}"));
        set_status(format!("正在应用 {name}"));
        set_open(false);
    }
}

fn selected_photo() -> Option<usize> {
    if let Some(PanelAction::SelectPhoto(slot)) = selected_protagonist_action() {
        photos::current().filter(|&focused| focused == slot)
    } else {
        None
    }
}

fn photo_save_target(scan_slot: usize) -> usize {
    let stored = PHOTO_SAVE_TARGET.load(Relaxed);
    (stored < photos::SLOTS.len())
        .then_some(stored)
        .unwrap_or(scan_slot)
}

fn photo_button_enabled(button: usize, slot: usize) -> bool {
    match button {
        0 => true,
        1 => photos::active_candidate_count() > 1,
        2 => photos::active_candidate_count() > 0,
        3 | 4 => photos::get(slot).is_some(),
        _ => false,
    }
}

fn visible_outfit_selection() -> Option<usize> {
    let slot = selected_slot();
    visible_wardrobe_slots()
        .into_iter()
        .any(|visible| visible == slot)
        .then_some(slot)
}

fn outfit_can_apply(slot: usize) -> bool {
    entry_filled(slot)
        && (!is_mix_tab() || crate::wears::guest_outfit_has_part(slot, selected_part()))
}

fn apply_outfit(action: PanelAction, slot: usize, label: String) {
    if action == PanelAction::Apply
        && is_mix_tab()
        && !crate::wears::guest_outfit_has_part(slot, selected_part())
    {
        set_status(format!(
            "{} 缺少“{}”组件，请选择其他服装或部位",
            entry_label(slot),
            selected_part().label()
        ));
        return;
    }
    if request_action(action, Some(slot)) {
        if action == PanelAction::Apply {
            settings::record_recent_outfit(slot);
        }
        begin_progress(format!("正在准备 {label}"));
        set_status(format!("正在穿戴 {label}"));
        set_open(false);
    }
}

fn apply_profile_index(index: usize) {
    let Some(key) = profile_key_for_index(index) else {
        set_status("请先切换到要使用的自定义模型槽，再管理该独立档案");
        return;
    };
    let Some(&(_, _)) = crate::profiles::PROFILE_KEYS.get(index) else {
        return;
    };
    let label = profile_display_label(&key);
    match crate::profiles::apply_profile(&key) {
        Ok(()) => {
            SELECTED_PROFILE.store(index as u8, Relaxed);
            set_status(format!("已应用 {label} 独立档案；设置将在游戏内自动生效"));
            set_open(false);
        }
        Err(reason) => set_status(format!("无法应用 {label} 档案：{reason}")),
    }
}

fn profile_import_needs_confirmation(record: &crate::profiles::ProfileRecord, source: u8) -> bool {
    let now = Instant::now();
    let mut preview = PROFILE_IMPORT_PREVIEW
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let confirmed = preview.as_ref().is_some_and(|(pending, kind, until)| {
        *kind == source && *until >= now && pending == record
    });
    if confirmed {
        *preview = None;
    } else {
        *preview = Some((record.clone(), source, now + Duration::from_secs(20)));
    }
    !confirmed
}

fn clicked(target: PanelTarget, double_click: bool) {
    if matches!(
        target,
        PanelTarget::Outfit(_)
            | PanelTarget::PlayerOutfit(_)
            | PanelTarget::Model(_)
            | PanelTarget::Profile(_)
            | PanelTarget::Part(_)
            | PanelTarget::Filter(_)
            | PanelTarget::ToggleFavorite
            | PanelTarget::WardrobeAction(_, _)
            | PanelTarget::PhotoButton(_, _)
            | PanelTarget::PhotoSaveTarget(_)
            | PanelTarget::ApplyModel(_)
            | PanelTarget::ConfigExport
            | PanelTarget::ConfigImport
            | PanelTarget::ProfileSave
            | PanelTarget::ProfileApply
            | PanelTarget::ProfileExport
            | PanelTarget::ProfileImportFile
            | PanelTarget::ProfileCopyCode
            | PanelTarget::ProfilePasteCode
    ) {
        sync_compact_focus(target);
    }
    match target {
        PanelTarget::Tab(tab) => {
            let wheel_root_choice = settings::ui_is_wheel() && WHEEL_ROOT.load(Relaxed);
            if wheel_root_choice {
                WHEEL_ROOT.store(false, Relaxed);
            }
            if wheel_root_choice || panel_tab() != tab {
                set_panel_tab(tab);
            }
            focus_compact_default();
            set_status(match tab {
                PanelTab::Wardrobe => "单击选中 · 双击穿戴 · 滚轮翻页",
                PanelTab::Protagonist => "单击选中 · 双击切换 · 滚轮翻页",
                PanelTab::PlayerOutfits => "选一个槽位，再保存当前穿搭",
                PanelTab::Profiles => "每个角色独立保存档案；支持文件与分享码",
                PanelTab::Mix => "先选替换部件，再单击服装 · 双击穿戴 · 滚轮翻页",
                PanelTab::Settings => "选择列表式或滚轮盘面板",
            });
        }
        PanelTarget::Page(_, direction) => {
            WHEEL_REMAINDER.store(0, Relaxed);
            scroll_panel(direction.step());
        }
        PanelTarget::Language => {
            toggle_panel_language();
        }
        PanelTarget::Profile(index) => {
            let was_selected = compact_item_is_selected(PanelTarget::Profile(index));
            SELECTED_PROFILE.store(index as u8, Relaxed);
            bump_selection();
            let Some(&(_, fallback_label)) = crate::profiles::PROFILE_KEYS.get(index) else {
                return;
            };
            let key = profile_key_for_index(index);
            let label = key
                .as_deref()
                .map_or_else(|| fallback_label.to_owned(), profile_display_label);
            let saved = key
                .as_deref()
                .is_some_and(|key| crate::profiles::has_profile_file(key));
            if double_click && saved {
                apply_profile_index(index);
            } else if was_selected
                && !double_click
                && linked_actions_section(PanelTarget::Profile(index)).is_some()
            {
                set_compact_section(CompactSection::ProfilesActions);
                set_status(format!("已选 {label} 档案 · 请选择保存、应用、导出或导入"));
            } else {
                set_status(format!(
                    "已选 {label} 档案 · {} · 再次单击打开档案操作",
                    if saved {
                        "已保存"
                    } else if index == 4 && key.is_none() {
                        "请先切换到自定义模型"
                    } else {
                        "未保存"
                    }
                ));
            }
        }
        PanelTarget::ProfileSave => {
            let Some(key) = selected_profile_key() else {
                set_status("请先切换到要保存的自定义模型槽");
                return;
            };
            let label = profile_display_label(&key);
            match crate::profiles::save_current_profile(&key) {
                Ok(_) => set_status(format!("已保存独立的 {label} 角色档案")),
                Err(reason) => set_status(format!("保存 {label} 档案失败：{reason}")),
            }
        }
        PanelTarget::ProfileApply => apply_profile_index(selected_profile_index()),
        PanelTarget::ProfileExport => {
            let Some(key) = selected_profile_key() else {
                set_status("请先切换到要导出的自定义模型槽");
                return;
            };
            let label = profile_display_label(&key);
            match crate::profiles::export_profile(&key) {
                Ok((path, code)) => {
                    let name = path
                        .file_name()
                        .map(|value| value.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "角色档案".to_owned());
                    set_status(format!(
                        "已导出 {label} 档案：{name}（分享码 {} 字符，可点“复制分享码”）",
                        code.len()
                    ));
                }
                Err(reason) => set_status(format!("导出 {label} 档案失败：{reason}")),
            }
        }
        PanelTarget::ProfileImportFile => {
            match crate::profiles::choose_profile_file(HWND_VALUE.load(Relaxed) as HWND) {
                Ok(Some(record)) => {
                    let label = profile_display_label(&record.key);
                    if profile_import_needs_confirmation(&record, 0) {
                        set_status(format!(
                            "已选择有效的 {label} 档案；20 秒内再次点击“导入档案”确认覆盖"
                        ));
                    } else {
                        match crate::profiles::save_record(&record) {
                            Ok(_) => {
                                let index = profile_index_for_key(&record.key);
                                SELECTED_PROFILE.store(index as u8, Relaxed);
                                set_status(format!("已导入 {label} 角色档案"));
                            }
                            Err(reason) => set_status(format!("导入档案失败：{reason}")),
                        }
                    }
                }
                Ok(None) => set_status("已取消导入角色档案"),
                Err(reason) => set_status(format!("无法导入角色档案：{reason}")),
            }
        }
        PanelTarget::ProfileCopyCode => {
            let Some(key) = selected_profile_key() else {
                set_status("请先切换到要复制分享码的自定义模型槽");
                return;
            };
            let label = profile_display_label(&key);
            match crate::profiles::copy_share_code(&key) {
                Ok(code) => set_status(format!(
                    "已复制 {label} 分享码（{} 字符），可直接发给同版本玩家",
                    code.len()
                )),
                Err(reason) => set_status(format!("复制分享码失败：{reason}")),
            }
        }
        PanelTarget::ProfilePasteCode => match crate::profiles::read_share_code_clipboard() {
            Ok(record) => {
                let label = profile_display_label(&record.key);
                if profile_import_needs_confirmation(&record, 1) {
                    set_status(format!(
                        "剪贴板是有效的 {label} 分享码；20 秒内再次点击“粘贴分享码”确认导入"
                    ));
                } else {
                    match crate::profiles::save_record(&record) {
                        Ok(_) => {
                            let index = profile_index_for_key(&record.key);
                            SELECTED_PROFILE.store(index as u8, Relaxed);
                            set_status(format!("已从分享码导入 {label} 角色档案"));
                        }
                        Err(reason) => set_status(format!("导入分享码失败：{reason}")),
                    }
                }
            }
            Err(reason) => set_status(format!("无法读取分享码：{reason}")),
        },
        PanelTarget::Part(part) => {
            SELECTED_PART.store(part as u8, Relaxed);
            set_compact_section(CompactSection::MixCatalog);
            let items = compact_items();
            if let Some(index) = items.iter().position(|item| {
                matches!(
                    item.target,
                    PanelTarget::Outfit(slot)
                        if crate::wears::guest_outfit_has_part(slot, part)
                ) && item.enabled
            }) {
                COMPACT_FOCUS.store(index as isize, Relaxed);
            }
            bump_selection();
            let available = visible_wardrobe_slots()
                .into_iter()
                .filter(|&slot| crate::wears::guest_outfit_has_part(slot, part))
                .count();
            let part_label = localize_ui(part.label());
            set_status(if settings::ui_is_english() {
                format!("Part: {part_label} · {available} matching outfits · double-click to apply")
            } else {
                format!("当前部件：{part_label} · 已显示 {available} 件可用服装 · 双击直接穿戴")
            });
        }
        PanelTarget::Filter(filter) => {
            select_wardrobe_filter(filter);
            let count = displayed_wardrobe_slots().len();
            set_status(match filter {
                WardrobeFilter::All => format!("已显示全部服装 · {count} 套"),
                WardrobeFilter::Favorites => {
                    format!("已筛选收藏 · {count} 套")
                }
                WardrobeFilter::Recent => {
                    format!("最近使用 · {count} 套（最新在前）")
                }
            });
        }
        PanelTarget::ToggleFavorite => {
            toggle_favorite_for_current_outfit();
        }
        PanelTarget::ConfigExport => match settings::export_settings_backup() {
            Ok(path) => {
                let name = path
                    .file_name()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "配置备份".to_owned());
                set_status(format!("配置已导出：{name}"));
            }
            Err(reason) => set_status(format!("导出配置失败：{reason}")),
        },
        PanelTarget::ConfigImport => {
            let now = Instant::now();
            let confirmed = {
                let mut armed = CONFIG_IMPORT_ARMED
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if armed.is_some_and(|until| now <= until) {
                    *armed = None;
                    true
                } else {
                    *armed = Some(now + Duration::from_secs(8));
                    false
                }
            };
            if confirmed {
                match settings::restore_latest_settings_backup() {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .map(|value| value.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "最近配置".to_owned());
                        set_status(format!("已恢复配置：{name}"));
                    }
                    Err(reason) => set_status(format!("恢复配置失败：{reason}")),
                }
            } else {
                set_status("请在 8 秒内再次点击“导入最近”确认恢复；不会改动游戏存档");
            }
        }
        PanelTarget::UiStyle(wheel) => {
            if settings::set_ui_style(wheel) {
                set_status(if wheel {
                    "界面样式已切换为滚轮盘，按 = 打开"
                } else {
                    "界面样式已切换为列表式，按 = 打开"
                });
                set_open(false);
            } else {
                set_status("界面样式保存失败");
            }
        }
        PanelTarget::Submenu(section) => set_compact_section(section),
        PanelTarget::WheelRoot => {
            if settings::ui_is_wheel() && !WHEEL_ROOT.load(Relaxed) {
                return_to_wheel_root();
            }
        }
        PanelTarget::Back => {
            if let Some(parent) = compact_section().parent() {
                set_compact_section(parent);
            } else {
                set_open(false);
            }
        }
        PanelTarget::Close => set_open(false),
        PanelTarget::ApplyModel(action) => apply_picked_model(action),
        PanelTarget::PhotoSaveTarget(slot) => {
            if slot >= photos::SLOTS.len() {
                set_status("保存槽不存在");
                return;
            }
            PHOTO_SAVE_TARGET.store(slot, Relaxed);
            set_compact_section(CompactSection::ModelsManage);
            bump_selection();
            set_status(format!(
                "保存目标已选：槽 {} · 点击“保存到槽 {}”确认写入",
                slot + 1,
                slot + 1
            ));
        }
        PanelTarget::PhotoButton(button, slot) => match button {
            0 => {
                clear_photo_action_guards();
                if request_action(PanelAction::SearchPhoto(slot), None) {
                    set_status("正在扫描 12 米内的女性角色");
                }
            }
            1 => {
                clear_photo_action_guards();
                photos::next();
                set_status(
                    photos::active_candidate_summary()
                        .map(|summary| format!("当前候选 {summary}"))
                        .unwrap_or_else(|| "没有其他候选，请重新扫描附近角色".to_owned()),
                );
                redraw();
            }
            2 => {
                let english = settings::ui_is_english();
                let target = photo_save_target(slot);
                if photos::get(target).is_some()
                    && !arm_photo_action(&PHOTO_OVERWRITE_ARMED, target)
                {
                    *PHOTO_DELETE_ARMED.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    set_status(if english {
                        format!(
                            "Slot {} already has a saved model. Click “Confirm Overwrite” within 8 seconds; nothing changed yet.",
                            target + 1
                        )
                    } else {
                        format!(
                            "槽 {} 已有保存角色；8 秒内再次点击“再次确认覆盖”才会替换，当前尚未改动",
                            target + 1
                        )
                    });
                } else if request_action(PanelAction::ConfirmPhoto(target), None) {
                    clear_photo_action_guards();
                    set_status(format!("正在核对候选并保存到槽 {}", target + 1));
                }
            }
            3 => apply_picked_model(PanelAction::SelectPhoto(slot)),
            4 => {
                let english = settings::ui_is_english();
                if !arm_photo_action(&PHOTO_DELETE_ARMED, slot) {
                    *PHOTO_OVERWRITE_ARMED
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = None;
                    let active_note = if settings::custom_model() == Some(slot) {
                        if english {
                            " It is currently active and will switch back only after confirmation."
                        } else {
                            "当前正在使用它，确认后会切回基础模型。"
                        }
                    } else {
                        ""
                    };
                    set_status(if english {
                        format!(
                            "Delete is armed only for Slot {}; click “Confirm Delete” within 8 seconds.{}",
                            slot + 1,
                            active_note
                        )
                    } else {
                        format!(
                            "仅对槽 {} 启用删除确认；8 秒内再次点击“再次确认删除”才会删除。{active_note}",
                            slot + 1
                        )
                    });
                } else if request_action(PanelAction::DeletePhoto(slot), None) {
                    clear_photo_action_guards();
                    set_status("正在删除槽位");
                    set_open(false);
                }
            }
            _ => {}
        },
        PanelTarget::Model(action) => {
            clear_photo_action_guards();
            let was_selected = compact_item_is_selected(PanelTarget::Model(action));
            SELECTED_PROTAGONIST.store(action.code(), Relaxed);
            let (saved, scan_slot) = match action {
                PanelAction::SelectPhoto(slot) => {
                    PHOTO_SAVE_TARGET.store(slot, Relaxed);
                    if photos::current() != Some(slot) {
                        photos::focus(slot);
                    }
                    (photos::get(slot).is_some(), Some(slot))
                }
                _ => {
                    photos::reset();
                    (true, None)
                }
            };
            if let Some(slot) = scan_slot.filter(|_| !saved) {
                set_compact_section(CompactSection::ModelsManage);
                let queued = request_action(PanelAction::SearchPhoto(slot), None);
                bump_selection();
                set_status(if queued {
                    format!(
                        "槽 {} 为空，已进入应用页并自动扫描 12 米内女性角色",
                        slot + 1
                    )
                } else {
                    format!(
                        "槽 {} 为空，已进入应用页；自动扫描未能排队，请点击“扫描附近”",
                        slot + 1
                    )
                });
                return;
            }
            if saved && double_click {
                apply_picked_model(action);
            } else if was_selected && !double_click {
                set_compact_section(CompactSection::ModelsManage);
                set_status(format!(
                    "已选 {} · 可应用、扫描、覆盖或删除",
                    action.character_name().unwrap_or("模型")
                ));
            } else {
                bump_selection();
                set_status(format!(
                    "已选 {} · {}",
                    action.character_name().unwrap_or("模型"),
                    if saved {
                        "再次单击打开管理 · 双击直接切换"
                    } else {
                        "空槽 · 再次单击打开管理"
                    }
                ));
            }
        }
        PanelTarget::Outfit(slot) => {
            let was_selected = compact_item_is_selected(PanelTarget::Outfit(slot));
            SELECTED_SLOT.store(slot as isize, Relaxed);
            bump_selection();
            let label = entry_label(slot);
            if double_click && outfit_can_apply(slot) {
                apply_outfit(PanelAction::Apply, slot, label);
            } else if double_click
                && is_mix_tab()
                && !crate::wears::guest_outfit_has_part(slot, selected_part())
            {
                set_status(format!(
                    "{} 缺少“{}”组件，请选择其他服装或部位",
                    label,
                    selected_part().label()
                ));
            } else if was_selected && !double_click {
                if let Some(section) = linked_actions_section(PanelTarget::Outfit(slot)) {
                    set_compact_section(section);
                    set_status(format!("已选 {label} · 请选择要执行的操作"));
                }
            } else {
                set_status(format!("已选 {label} · 再次单击打开操作 · 双击直接穿戴"));
            }
        }
        PanelTarget::PlayerOutfit(slot) => {
            let was_selected = compact_item_is_selected(PanelTarget::PlayerOutfit(slot));
            SELECTED_PLAYER_OUTFIT.store(slot as isize, Relaxed);
            bump_selection();
            let label = settings::slot_label(slot);
            if double_click && settings::user_preset_filled(slot) {
                apply_outfit(PanelAction::ApplyPlayerOutfit, slot, label);
            } else if was_selected && !double_click {
                set_compact_section(CompactSection::OutfitsActions);
                set_status(format!("已选 {label} · 可保存、应用或切换"));
            } else {
                set_status(format!("已选 {label} · 再次单击打开操作 · 双击直接穿戴"));
            }
        }
        PanelTarget::WardrobeAction(action, slot) => match (action, slot) {
            (PanelAction::OpenPlayerOutfits, _) => {
                clicked(PanelTarget::Tab(PanelTab::PlayerOutfits), false)
            }
            (PanelAction::Apply, Some(slot)) => apply_outfit(action, slot, entry_label(slot)),
            (PanelAction::ApplyPlayerOutfit, Some(slot)) => {
                apply_outfit(action, slot, settings::slot_label(slot))
            }
            (PanelAction::RestoreOriginal, _) => {
                if request_action(action, None) {
                    begin_progress("正在完整恢复原版露西亚");
                    set_status("正在清理 Mod 缓存并恢复原版模型与穿搭");
                    set_open(false);
                }
            }
            (PanelAction::ExportDiagnostics, _) => {
                if request_action(action, None) {
                    set_status("正在导出诊断日志");
                }
            }
            _ => {
                request_action(action, slot);
            }
        },
    }
}

unsafe fn draw_text_in_rect(
    hdc: HDC,
    mut rect: RECT,
    value: &str,
    font: HFONT,
    color: u32,
    alignment: u32,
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
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | alignment,
        );
        SelectObject(hdc, old);
    }
}

unsafe fn text_in_rect_raw(
    hdc: HDC,
    rect: RECT,
    value: &str,
    font: HFONT,
    color: u32,
    centered: bool,
) {
    unsafe {
        draw_text_in_rect(
            hdc,
            rect,
            value,
            font,
            color,
            if centered { DT_CENTER } else { DT_LEFT },
        );
    }
}

unsafe fn text_in_rect_right_raw(hdc: HDC, rect: RECT, value: &str, font: HFONT, color: u32) {
    unsafe {
        draw_text_in_rect(hdc, rect, value, font, color, DT_RIGHT);
    }
}

unsafe fn text_in_rect(hdc: HDC, rect: RECT, value: &str, font: HFONT, color: u32, centered: bool) {
    let localized = localize_ui(value);
    unsafe {
        text_in_rect_raw(hdc, rect, &localized, font, color, centered);
    }
}

unsafe fn text_in_rect_right(hdc: HDC, rect: RECT, value: &str, font: HFONT, color: u32) {
    let localized = localize_ui(value);
    unsafe {
        text_in_rect_right_raw(hdc, rect, &localized, font, color);
    }
}

/// Translate all panel text at the final drawing boundary so dynamic status messages, outfit
/// labels, and static controls follow the same persistent language selection.
fn localize_ui(value: &str) -> String {
    if !settings::ui_is_english() {
        return value.to_owned();
    }
    localize_english(value)
}

fn localize_english(value: &str) -> String {
    const EXACT: &[(&str, &str)] = &[
        ("造型工作台", "STYLE STUDIO"),
        ("衣橱视图", "OUTFIT VIEWS"),
        ("☆ 收藏当前", "☆ Favorite"),
        ("★ 已收藏", "★ Favorited"),
        ("导出配置", "Export Config"),
        ("导入最近", "Import Latest"),
        ("界面设置", "Interface Settings"),
        ("列表式面板", "List Panel"),
        ("右上角紧凑列表", "Compact top-right list"),
        ("滚轮盘面板", "Radial Wheel"),
        ("环形菜单 · 鼠标与手柄操作", "Radial menu · mouse and gamepad"),
        (
            "界面样式已切换为滚轮盘，按 = 打开",
            "Panel style set to Radial Wheel; press = to open",
        ),
        (
            "界面样式已切换为列表式，按 = 打开",
            "Panel style set to List; press = to open",
        ),
        ("界面样式保存失败", "Could not save panel style"),
        ("保存当前", "Save Current"),
        ("应用档案", "Apply Profile"),
        ("导出档案", "Export Profile"),
        ("导入档案", "Import Profile"),
        ("复制分享码", "Copy Share Code"),
        ("粘贴分享码", "Paste Share Code"),
        ("当前角色", "Current Character"),
        ("独立档案", "Independent Profile"),
        ("MANDYLOVE++ · 角色档案", "MANDY'S CHARACTER STUDIO · PROFILES"),
        (
            "每个角色独立保存模型、体型、当前服装选择、套装库、收藏与最近记录。",
            "Each character independently stores model, body, outfit selection, outfit libraries, favorites and recents.",
        ),
        (
            "档案仅包含稳定模型/服装哈希，不包含游戏存档、账号或运行地址；导入会先校验，失败不改当前配置。",
            "Profiles contain stable model/outfit hashes only, never game saves, accounts or runtime addresses. Imports are validated before any current setting changes.",
        ),
        (
            "单击选择档案 · 双击已保存档案可直接应用 · 导出和分享码完全离线",
            "Click to select · Double-click a saved profile to apply · Export and share codes work offline",
        ),
        ("再次单击打开档案操作", "Click again for profile actions"),
        ("再次单击打开管理 · 双击直接切换", "Click again for management · Double-click to apply"),
        ("再次单击打开管理", "Click again for management"),
        ("再次单击打开操作 · 双击直接穿戴", "Click again for actions · Double-click to apply"),
        ("再次单击打开操作", "Click again for actions"),
        ("双击直接穿戴", "Double-click to apply"),
        ("双击直接切换", "Double-click to apply"),
        ("请选择要执行的操作", "choose an action"),
        ("请选择保存、应用、导出或导入", "save, apply, export or import"),
        ("可保存、应用或切换", "save, apply or toggle"),
        ("可应用、扫描、覆盖或删除", "apply, scan, overwrite or delete"),
        ("已显示全部服装", "Showing all outfits"),
        ("已筛选收藏", "Favorites filter"),
        ("最近使用", "Recent"),
        (
            "请先在服装或混搭页选择服装",
            "Select an outfit on Outfits or Mix first",
        ),
        ("当前没有可收藏的服装", "No outfit is available to favorite"),
        ("已取消收藏", "Removed favorite"),
        ("已收藏", "Favorited"),
        ("收藏状态保存失败，原收藏保持不变", "Could not save favorite; previous state kept"),
        ("配置已导出：", "Config exported: "),
        ("导出配置失败：", "Config export failed: "),
        (
            "请在 8 秒内再次点击“导入最近”确认恢复；不会改动游戏存档",
            "Click Import Latest again within 8 seconds to confirm; game saves are unchanged",
        ),
        ("已恢复配置：", "Config restored: "),
        ("恢复配置失败：", "Config restore failed: "),
        (
            "还没有收藏服装：选中一套后点击左侧“☆ 收藏当前”",
            "No favorites yet: select an outfit, then click ☆ Favorite on the left",
        ),
        (
            "还没有最近使用记录：应用一套服装后会自动出现在这里",
            "No recent outfits yet: applied outfits will appear here automatically",
        ),
        ("滚轮翻页", "Scroll to browse"),
        ("= 或 Esc 关闭", "= or Esc to close"),
        ("整套服装", "Outfits"),
        ("组件混搭", "Mix & Match"),
        ("人物模型", "Characters"),
        ("我的套装", "My Outfits"),
        ("角色档案", "Profiles"),
        ("整套", "Full Outfit"),
        ("上衣", "Top"),
        ("外套", "Outerwear"),
        ("下装", "Bottom"),
        ("连体装", "One-piece"),
        ("全身", "One-piece"),
        ("鞋子", "Shoes"),
        ("袜子", "Socks"),
        ("缺部件", "Missing part"),
        ("穿戴部件", "Apply Part"),
        ("穿戴所选", "Apply Selected"),
        ("穿戴所选部件", "Apply Selected Part"),
        ("穿戴所选套装", "Apply Selected Outfit"),
        ("裸装", "Nude"),
        ("切换衣服", "Toggle Outfit"),
        ("关闭面板", "Close Panel"),
        ("保存当前穿搭", "Save Current Outfit"),
        ("应用所选模型", "Apply Selected Model"),
        ("完整恢复原版露西亚", "Full Restore Lucia"),
        ("导出诊断日志", "Export Diagnostics"),
        ("全部服装", "All Outfits"),
        ("收藏当前服装", "Favorite This Outfit"),
        ("取消收藏当前服装", "Remove Favorite"),
        ("先选择服装", "Select an outfit first"),
        ("先选择可用模型", "Select a usable model first"),
        ("切换替换部件", "Change Part"),
        ("当前部件", "Current Part"),
        ("已拥有", "Owned"),
        ("未加载", "Not Loaded"),
        ("按确认选择", "Confirm to Select"),
        ("再次确认切换", "Confirm Again to Switch"),
        ("再次确认穿戴", "Confirm Again to Apply"),
        ("返回上级", "Back"),
        ("服装分类", "Outfit Categories"),
        ("原版套装", "Native Outfits"),
        ("精选服装", "Curated Outfits"),
        ("我的收藏", "My Favorites"),
        ("服装操作", "Outfit Actions"),
        ("穿戴所选服装", "Apply Selected Outfit"),
        ("打开我的套装", "Open My Outfits"),
        ("保存穿搭与配置", "Saved outfits & config"),
        ("模型分类", "Model Categories"),
        ("内置模型", "Built-in Models"),
        ("自定义模型 1–10", "Custom Models 1–10"),
        ("自定义模型 11–20", "Custom Models 11–20"),
        ("自定义模型 21–30", "Custom Models 21–30"),
        ("应用与槽位管理", "Apply & Slot Management"),
        ("选择保存槽位", "Choose Save Slot"),
        ("保存目标已选：", "Save destination selected: "),
        ("保存到槽", "Save to Slot"),
        ("已有角色 · 将覆盖", "Saved character · will overwrite"),
        ("空槽 · 可保存", "Empty · ready to save"),
        ("当前目标：槽", "Current target: Slot"),
        (
            "已进入应用页并自动扫描 12 米内女性角色",
            "Opened management and started scanning nearby female characters",
        ),
        (
            "已进入应用页；自动扫描未能排队，请点击“扫描附近”",
            "Opened management; automatic scan could not queue, use Scan Nearby",
        ),
        ("点击“保存到槽", "Click Save to Slot"),
        ("”确认写入", " to confirm"),
        ("恢复与诊断", "Restore & Diagnostics"),
        ("完整恢复、导出日志、关闭", "Restore, export logs, close"),
        ("选择替换部位", "Choose Part"),
        ("可混搭服装", "Mixable Outfits"),
        ("浏览可混搭服装", "Browse Mixable Outfits"),
        ("穿戴与操作", "Apply & Actions"),
        ("我的套装槽", "My Outfit Slots"),
        ("套装槽位", "Outfit Slots"),
        ("套装与配置操作", "Outfit & Config Actions"),
        ("档案列表", "Profile List"),
        ("档案操作", "Profile Actions"),
        ("移动键 选择 · 确认键 应用 · 取消键 关闭", "Move Keys: Select · Confirm: Apply · Cancel: Close"),
        ("= 开关面板 · 左右键切换分类 · 滚轮翻页", "= Toggle · Left/Right: Category · Wheel: Page"),
        ("扫描附近", "Scan Nearby"),
        ("下一个候选", "Next Candidate"),
        ("确认保存", "Confirm Save"),
        ("应用槽位", "Apply Slot"),
        ("删除槽位", "Delete Slot"),
        ("12 米内女性角色", "Females ≤12 m"),
        ("先扫描附近角色", "Scan first"),
        ("保存并立即应用", "Save & apply now"),
        ("先查找并核对候选", "Scan first"),
        ("应用已保存槽位", "Apply saved slot"),
        ("移除槽位和资源引用", "Delete slot + cache"),
        ("查找", "Find NPC"),
        ("下一人", "Next NPC"),
        ("保存", "Save"),
        ("使用槽位", "Use Slot"),
        ("删除", "Delete"),
        ("上一页", "Previous"),
        ("下一页", "Next"),
        ("原版露西亚", "Original Lucia"),
        ("恢复原生", "Restore Default"),
        ("特殊角色", "Special Character"),
        ("Moore · 特殊角色", "Moore · Special Character"),
        ("原版套装", "Native Outfit"),
        ("我的套装", "My Outfit"),
        ("原版服装", "Native"),
        ("无效服装", "Invalid outfit"),
        ("未知来源", "Unknown source"),
        ("已就绪", "Ready"),
        ("待加载", "Not loaded"),
        ("已保存", "Saved"),
        ("未保存", "Not saved"),
        ("全部", "All"),
        ("收藏", "Favorites"),
        ("最近", "Recent"),
        ("空槽", "Empty"),
        ("使用中", "Active"),
        ("点击卡片选择", "Click a card to select"),
        ("应用所选模型", "Apply Selected Model"),
        ("完整恢复原版", "Full Restore"),
        ("导出诊断", "Export Diagnostics"),
        ("正在完整恢复原版露西亚", "Restoring original Lucia"),
        ("正在清理 Mod 缓存并恢复原版模型与穿搭", "Clearing Mod caches and restoring native appearance"),
        ("正在释放模型与服装缓存", "Releasing model and outfit caches"),
        ("正在等待游戏应用原版露西亚", "Waiting for the game to apply original Lucia"),
        ("选空槽 → 查找 → 保存", "Select empty slot → Find → Save"),
        (
            "单击选中 · 双击穿戴 · 滚轮翻页",
            "Click to select · Double-click to apply · Scroll to browse",
        ),
        (
            "先选替换部件，再单击服装 · 双击穿戴 · 滚轮翻页",
            "Choose a part, click an outfit, then double-click to apply · Scroll to browse",
        ),
        (
            "选择部件，再双击服装只替换该部位；其余穿搭与发型妆容保留。",
            "Choose a part, then double-click an outfit to replace only that part; all other clothes, hair and make-up stay.",
        ),
        (
            "单击服装选择 · 双击穿戴所选部件 · 保存当前穿搭可保留混搭结果",
            "Click an outfit to select · Double-click to apply that part · Save Current Outfit to keep the mix",
        ),
        ("当前替换部件：", "Active part: "),
        (
            "当前服装缺此部件，请选择未标记“缺部件”的服装",
            "This outfit lacks that part; choose one not marked Missing part",
        ),
        (
            "单击服装选择，双击直接穿戴",
            "Click an outfit to select, or double-click to apply",
        ),
        (
            "MANDYLOVE++ · 组件混搭",
            "MANDY'S CHARACTER STUDIO · MIX & MATCH",
        ),
        ("套精选 · 当前", " curated · Active "),
        (
            "没有可用的精选服装组件",
            "No curated clothing components are available",
        ),
        ("这套记录没有“", "This record has no “"),
        (
            "”组件，请改选其他部位或整套",
            "”; choose another part or Full Outfit",
        ),
        ("缺少“", " lacks “"),
        (
            "”组件，请选择其他服装或部位",
            "”; choose another outfit or part",
        ),
        ("正在直接加载 ", "Loading "),
        (
            "”；不需要先遇到来源角色，当前模型的脸和身体保持固定",
            "”; no source NPC needs to be nearby, and the current model identity stays fixed.",
        ),
        (
            "单击选中 · 双击切换 · 滚轮翻页",
            "Click to select · Double-click to switch · Scroll to browse",
        ),
        (
            "选一个槽位，再保存当前穿搭",
            "Select a slot, then save your current outfit",
        ),
        (
            "保存当前穿搭，不切换模型或服装。保存到已有槽会覆盖该槽。",
            "Save your current outfit without changing models or clothes. Saving to a filled slot replaces it.",
        ),
        (
            "单击选槽 · 保存当前穿搭 · 双击已保存的套装可直接穿戴",
            "Click a slot to select · Save current outfit · Double-click a saved outfit to apply",
        ),
        ("MANDYLOVE++ · 我的套装", "MANDY'S CHARACTER STUDIO · MY OUTFITS"),
        ("MANDYLOVE++ · 整套服装", "MANDY'S CHARACTER STUDIO · OUTFITS"),
        ("MANDY · 高定衣橱", "MANDY'S CHARACTER STUDIO"),
        ("MANDYLOVE++", "MANDY'S CHARACTER STUDIO"),
        ("套装换装 · 模型切换", "Outfits · Character switching"),
        ("已获得新服装", "Outfit acquired"),
        ("获得服装", "Outfit acquired"),
        ("已选 · 空槽", "Selected · Empty"),
        ("Mandy 自带", "Mandy Native"),
        ("已选", "Selected"),
        ("当前", "Current"),
        ("正在应用", "Applying"),
        ("正在穿戴", "Applying"),
        ("正在删除槽位", "Deleting slot"),
        ("上一项操作还在处理", "The previous action is still processing"),
        ("裸装开启", "Nude enabled"),
        ("自由换装", "Free outfit"),
        ("请选择本页服装", "Select an outfit on this page"),
        ("已选 · ", "Selected · "),
        ("已选 ", "Selected "),
        ("当前 · ", "Current · "),
        ("使用 ", "Using "),
        ("套装 ", "Outfit "),
        (" / ", " / "),
        ("单击选中", "Click to select"),
        ("双击切换", "Double-click to switch"),
        ("双击穿戴", "Double-click to apply"),
        ("滚轮翻页", "Scroll to browse"),
        ("已保存 ", "Saved "),
        ("第 ", "Page "),
        (" 页", ""),
        ("主角造型", "Character Studio"),
        ("已选模型", "Selected model"),
        ("角色", "Character"),
        ("中文", "Chinese"),
        ("首饰", "Jewelry"),
        ("化妆", "Makeup"),
        ("发型", "Hairstyle"),
        ("服装", "Clothing"),
        ("衣服", "Outfit"),
        ("自定义", "Custom"),
        ("切换", "Switch"),
        ("已删除", "Deleted"),
        ("已确认", "Confirmed"),
        ("保存失败", "Save failed"),
        ("保存成功", "Saved"),
        ("应用失败", "Apply failed"),
        ("应用成功", "Applied"),
        ("读取中", "Loading"),
        ("等待", "Waiting"),
        ("当前模型", "Current model"),
        ("已选槽位", "Selected slot"),
        ("空槽位", "Empty slot"),
        ("槽位", "slot"),
        ("加载", "Load"),
        ("打开", "Open"),
        ("确认", "Confirm"),
        ("应用", "Apply"),
        ("选择", "Select"),
        ("使用", "Use"),
        ("空", "Empty"),
        ("第", "Page "),
        ("套装", "Outfit"),
        ("泳装", "Swimwear"),
        ("比基尼", "Bikini"),
        ("牛仔短裤", "Denim shorts"),
        ("做旧牛仔短裤", "Distressed denim shorts"),
        ("牛仔裤", "Jeans"),
        ("热裤", "Short shorts"),
        ("短款T恤", "Cropped tee"),
        ("短款背心", "Cropped tank"),
        ("修身背心", "Fitted tank"),
        ("休闲背心", "Casual tank"),
        ("露腰背心", "Cropped tank"),
        ("露腰上衣", "Cropped top"),
        ("露脐T恤", "Crop tee"),
        ("卡其短裤", "Khaki shorts"),
        ("连衣裙", "Dress"),
        ("迷你裙", "Mini skirt"),
        ("紧身裙", "Fitted skirt"),
        ("紧身裤", "Leggings"),
        ("短款夹克", "Cropped jacket"),
        ("牛仔夹克", "Denim jacket"),
        ("夹克", "Jacket"),
        ("高跟鞋", "Heels"),
        ("裤袜", "Tights"),
        ("丁字裤", "Thong"),
        ("背心", "Tank"),
        ("短裤", "Shorts"),
        ("黑色", "Black"),
        ("深色", "Dark"),
        ("银色", "Silver"),
        ("金属色", "Metallic"),
        ("亮片", "Sequin"),
        ("舞台", "Stage"),
        ("舞者", "Dancer"),
        ("套装", "Set"),
        (" + ", " + "),
    ];

    let mut translated = value.to_owned();
    for (source, target) in EXACT {
        translated = translated.replace(source, target);
    }
    let mut english = String::with_capacity(translated.len());
    let mut in_cjk = false;
    for ch in translated.chars() {
        let cjk = matches!(
            ch as u32,
            0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
        );
        if cjk {
            if !in_cjk {
                english.push_str("Details");
                in_cjk = true;
            }
        } else {
            in_cjk = false;
            english.push(ch);
        }
    }
    english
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
            let pen = CreatePen(PS_SOLID, border_width, effective_border);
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

unsafe fn stroke_round_rect(hdc: HDC, bounds: RECT, radius: i32, border: u32, border_width: i32) {
    unsafe {
        let brush = GetStockObject(NULL_BRUSH);
        let old_brush = SelectObject(hdc, brush);
        let pen = CreatePen(PS_SOLID, border_width, border);
        if !pen.is_null() {
            let old_pen = SelectObject(hdc, pen);
            RoundRect(
                hdc,
                bounds.left + border_width / 2,
                bounds.top + border_width / 2,
                bounds.right - border_width / 2,
                bounds.bottom - border_width / 2,
                radius * 2,
                radius * 2,
            );
            SelectObject(hdc, old_pen);
            DeleteObject(pen);
        }
        SelectObject(hdc, old_brush);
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

const PANEL_TABS: [(PanelTab, &str); 6] = [
    (PanelTab::Wardrobe, "服装"),
    (PanelTab::Protagonist, "模型"),
    (PanelTab::PlayerOutfits, "套装"),
    (PanelTab::Profiles, "档案"),
    (PanelTab::Mix, "混搭"),
    (PanelTab::Settings, "设置"),
];

// The wheel deliberately exposes only five large destinations. Saved Outfits remains available
// from the compact list and from the Wardrobe wheel section.
const WHEEL_TABS: [(PanelTab, &str); 5] = [
    (PanelTab::Wardrobe, "服装"),
    (PanelTab::Protagonist, "模型"),
    (PanelTab::Mix, "混搭"),
    (PanelTab::Profiles, "档案"),
    (PanelTab::Settings, "设置"),
];

unsafe fn paint_tabs(hdc: HDC, font: HFONT, small: HFONT) {
    unsafe {
        round_rect_colored(hdc, rect(24, 78, 152, 418), 14, SURFACE, BORDER, 1);
        text_in_rect(hdc, sidebar_title_rect(), "造型工作台", small, GOLD, false);
        text_in_rect(
            hdc,
            rect(36, 440, 128, 20),
            "滚轮翻页",
            small,
            TEXT_MUTED,
            false,
        );
        text_in_rect(
            hdc,
            rect(36, 464, 128, 20),
            "= 或 Esc 关闭",
            small,
            TEXT_MUTED,
            false,
        );
        paint_button(
            hdc,
            language_button_rect(),
            if settings::ui_is_english() {
                "EN  /  中文"
            } else {
                "中文  /  EN"
            },
            small,
            LANGUAGE_BUTTON_MOTION,
            true,
            false,
            false,
        );
    }
    for (tab, label) in PANEL_TABS {
        let selected = panel_tab() == tab;
        let (hover, press) = interaction_levels(tab_motion(tab));
        let mut fill = if selected {
            mix_color(SURFACE_SELECTED, SURFACE_PRIMARY_HOVER, hover / 3)
        } else {
            mix_color(SURFACE_BUTTON, SURFACE_BUTTON_HOVER, hover)
        };
        fill = mix_color(fill, INK_PRESSED, press / 5);
        let border = if selected {
            mix_color(GOLD, GOLD_BRIGHT, hover / 2)
        } else {
            mix_color(BORDER, BORDER_HOVER, hover)
        };
        let bounds = tab_rect(tab);
        unsafe {
            round_rect_colored(hdc, bounds, 12, fill, border, if selected { 2 } else { 1 });
            let text_color = if selected {
                mix_color(TEXT, GOLD_BRIGHT, hover / 3)
            } else {
                mix_color(TEXT_MUTED, TEXT, hover)
            };
            text_in_rect(hdc, bounds, label, font, text_color, true);
            if selected {
                round_rect_colored(
                    hdc,
                    rect(bounds.left + 7, bounds.top + 10, 3, TAB_H - 20),
                    2,
                    GOLD_BRIGHT,
                    NO_BORDER,
                    1,
                );
            }
        }
    }
    if panel_tab() == PanelTab::Wardrobe {
        text_in_rect(hdc, rect(36, 282, 128, 20), "衣橱视图", small, GOLD, false);
        let favorites = settings::favorite_outfit_slots().len();
        let recent = settings::recent_outfit_slots().len();
        for (filter, label) in [
            (WardrobeFilter::All, format!("全部 · {PANEL_SLOTS}")),
            (WardrobeFilter::Favorites, format!("收藏 · {favorites}")),
            (WardrobeFilter::Recent, format!("最近 · {recent}")),
        ] {
            paint_button(
                hdc,
                wardrobe_filter_rect(filter as usize),
                &label,
                small,
                PanelTarget::Filter(filter).motion(),
                true,
                active_wardrobe_filter() == filter,
                false,
            );
        }
        let favorite_slot = visible_outfit_selection();
        paint_button(
            hdc,
            favorite_selected_rect(),
            if favorite_slot.is_some_and(settings::is_favorite_outfit) {
                "★ 已收藏"
            } else {
                "☆ 收藏当前"
            },
            small,
            PanelTarget::ToggleFavorite.motion(),
            favorite_slot.is_some(),
            false,
            false,
        );
    }
}

const PHOTO_BUTTONS: [&str; 5] = ["扫描附近", "下一个候选", "确认保存", "应用槽位", "删除槽位"];

fn photo_button_rect(index: usize) -> RECT {
    rect(
        CONTENT_X + index as i32 * PHOTO_BUTTON_STEP,
        PHOTO_BUTTON_Y,
        PHOTO_BUTTON_W,
        44,
    )
}

fn photo_button(x: i32, y: i32) -> Option<usize> {
    (0..PHOTO_BUTTONS.len()).find(|&index| hit_rect(photo_button_rect(index), x, y))
}

unsafe fn paint_button(
    hdc: HDC,
    bounds: RECT,
    label: &str,
    font: HFONT,
    motion: isize,
    enabled: bool,
    primary: bool,
    danger: bool,
) {
    let (hover, press) = if enabled {
        interaction_levels(motion)
    } else {
        (0, 0)
    };
    let (base, hot, border) = if !enabled {
        (SURFACE, SURFACE, BORDER)
    } else if primary {
        (SURFACE_PRIMARY, SURFACE_PRIMARY_HOVER, GOLD)
    } else if danger {
        (SURFACE_DANGER, SURFACE_DANGER_HOVER, ROSE)
    } else {
        (SURFACE_BUTTON, SURFACE_BUTTON_HOVER, BORDER)
    };
    let fill = mix_color(mix_color(base, hot, hover), INK_PRESSED, press / 5);
    unsafe {
        round_rect_colored(
            hdc,
            bounds,
            12,
            fill,
            mix_color(border, GOLD_BRIGHT, hover / 3),
            1,
        );
        text_in_rect(
            hdc,
            bounds,
            label,
            font,
            if enabled { TEXT } else { TEXT_DIM },
            true,
        );
    }
}

unsafe fn paint_pagination(hdc: HDC, tab: PanelTab, font: HFONT) {
    let (current, pages) = page_position(tab);
    for (direction, label) in [
        (PageDirection::Previous, "上一页"),
        (PageDirection::Next, "下一页"),
    ] {
        let enabled = apply_page_delta(current, pages, direction.step()) != current;
        unsafe {
            paint_button(
                hdc,
                nav_rect(tab, direction),
                label,
                font,
                page_motion(tab, direction),
                enabled,
                false,
                false,
            );
        }
    }
    let bounds = rect(
        712,
        nav_rect(tab, PageDirection::Previous).top + 1,
        112,
        PAGE_NAV_H - 2,
    );
    unsafe {
        round_rect_colored(hdc, bounds, 12, SURFACE, BORDER, 1);
        text_in_rect(
            hdc,
            bounds,
            &format!("{} / {}", current + 1, pages),
            font,
            GOLD_BRIGHT,
            true,
        );
    }
}

unsafe fn paint_panel_status(hdc: HDC, font: HFONT, default: &str) {
    let status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    let text = if status.is_empty() { default } else { &status };
    unsafe {
        round_rect_colored(
            hdc,
            rect(24, 506, CONTENT_RIGHT - 24, 28),
            10,
            SURFACE,
            BORDER,
            1,
        );
        ellipse_colored(hdc, rect(38, 516, 8, 8), GOLD);
        text_in_rect(
            hdc,
            rect(56, 506, CONTENT_RIGHT - 72, 28),
            text,
            font,
            TEXT_MUTED,
            false,
        );
    }
}

unsafe fn paint_mix_page(
    hdc: HDC,
    title: HFONT,
    body: HFONT,
    small: HFONT,
    detail: HFONT,
    tiny: HFONT,
) {
    let part = selected_part();
    let selected = visible_outfit_selection();
    let visible_slots = visible_wardrobe_slots();
    let pulse = selection_pulse();
    unsafe {
        round_rect_colored(hdc, rect(34, 18, 36, 32), 10, SURFACE_SELECTED, GOLD, 2);
        text_in_rect(hdc, rect(34, 18, 36, 32), "M", title, GOLD_BRIGHT, true);
        text_in_rect(
            hdc,
            rect(82, 16, 560, 36),
            "MANDYLOVE++ · 组件混搭",
            title,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            rect(660, 22, 276, 26),
            &format!(
                "{} 套精选 · 当前 {}",
                roster::GUEST_OUTFITS.len(),
                part.label()
            ),
            detail,
            TEXT_MUTED,
            true,
        );

        for (index, candidate) in MIX_PARTS.into_iter().enumerate() {
            paint_button(
                hdc,
                mix_part_rect(index),
                candidate.label(),
                small,
                PanelTarget::Part(candidate).motion(),
                true,
                part == candidate,
                false,
            );
        }

        for (visible, slot) in visible_slots.iter().copied().enumerate() {
            let bounds = slot_rect(visible);
            let selected_card = Some(slot) == selected;
            let has_part = crate::wears::guest_outfit_has_part(slot, part);
            let owned = slot_resources_loaded(slot);
            let (hover, press) = interaction_levels(slot_motion(slot));
            let mut fill = if selected_card {
                mix_color(SURFACE_SELECTED, SURFACE_PRIMARY_HOVER, hover.min(120) / 3)
            } else if has_part {
                mix_color(SURFACE, SURFACE_HOVER, hover)
            } else {
                mix_color(SURFACE_DANGER, SURFACE_HOVER, hover / 2)
            };
            fill = mix_color(fill, INK_PRESSED, press / 5);
            let border = if selected_card {
                mix_color(GOLD, GOLD_BRIGHT, pulse.max(hover / 2))
            } else if has_part {
                mix_color(BORDER, BORDER_HOVER, hover)
            } else {
                mix_color(ROSE, BORDER_HOVER, hover / 2)
            };
            round_rect_colored(
                hdc,
                bounds,
                12,
                fill,
                border,
                if selected_card || hover > 96 { 2 } else { 1 },
            );
            if selected_card {
                round_rect_colored(
                    hdc,
                    rect(bounds.left + 7, bounds.top + 11, 3, SLOT_H - 22),
                    2,
                    GOLD_BRIGHT,
                    NO_BORDER,
                    1,
                );
            }
            let (source, description) = guest_outfit(slot).map_or_else(
                || ("未知来源".to_string(), "无效服装".to_string()),
                |outfit| (outfit.category.to_string(), outfit.label.to_string()),
            );
            let source = if settings::is_favorite_outfit(slot) {
                format!("★ {source}")
            } else {
                source
            };
            let source = shorten(&source, 10);
            let description = if settings::ui_is_english() {
                localize_english(&description)
            } else {
                description
            };
            let description = shorten(&description, 15);
            let (state, state_color, state_bg) = if !has_part {
                ("缺部件", ROSE, SURFACE_DANGER)
            } else if owned {
                ("已就绪", SUCCESS, SUCCESS_BG)
            } else {
                ("待加载", WARNING, WARNING_BG)
            };
            let text_color = if has_part { TEXT } else { TEXT_DIM };
            text_in_rect(
                hdc,
                rect(bounds.left + 16, bounds.top + 4, SLOT_W - 102, 18),
                &source,
                detail,
                if selected_card { GOLD_BRIGHT } else { GOLD_DIM },
                false,
            );
            text_in_rect(
                hdc,
                rect(bounds.left + 16, bounds.top + 23, SLOT_W - 102, 26),
                &description,
                small,
                text_color,
                false,
            );
            let state_rect = rect(bounds.left + SLOT_W - 86, bounds.top + 14, 72, 24);
            round_rect_colored(hdc, state_rect, 11, state_bg, state_color, 1);
            text_in_rect(hdc, state_rect, state, tiny, state_color, true);
        }

        if visible_slots.is_empty() {
            text_in_rect(
                hdc,
                rect(CONTENT_X, 250, CONTENT_RIGHT - CONTENT_X, 70),
                "没有可用的精选服装组件",
                body,
                TEXT_MUTED,
                true,
            );
        }

        paint_pagination(hdc, PanelTab::Mix, detail);
        for (index, (action, label)) in WARDROBE_BUTTONS.into_iter().enumerate() {
            let primary = action == PanelAction::Apply;
            let enabled = !primary || selected.is_some_and(outfit_can_apply);
            paint_button(
                hdc,
                wardrobe_button_rect(index),
                if primary { "穿戴部件" } else { label },
                small,
                action_motion(action),
                enabled,
                primary,
                action == PanelAction::Naked,
            );
        }
        paint_panel_status(
            hdc,
            detail,
            "单击服装选择 · 双击穿戴所选部件 · 保存当前穿搭可保留混搭结果",
        );
    }
}

unsafe fn paint_player_outfits(hdc: HDC, title: HFONT, body: HFONT, detail: HFONT) {
    let selected = player_outfit_slot();
    unsafe {
        text_in_rect(
            hdc,
            rect(34, 16, 480, 40),
            "MANDYLOVE++ · 我的套装",
            title,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            rect(CONTENT_X, 88, 700, 36),
            "保存当前穿搭，不切换模型或服装。保存到已有槽会覆盖该槽。",
            detail,
            TEXT_MUTED,
            false,
        );
        for index in 0..settings::USER_PRESET_SLOTS {
            let slot = settings::USER_PRESET_START + index;
            let bounds = slot_rect(index);
            let filled = settings::user_preset_filled(slot);
            let (hover, press) = interaction_levels(PanelTarget::PlayerOutfit(slot).motion());
            let marked = selected == Some(slot);
            let base = if marked { SURFACE_SELECTED } else { SURFACE };
            let fill = mix_color(
                mix_color(base, SURFACE_HOVER, hover / 2),
                INK_PRESSED,
                press / 5,
            );
            round_rect_colored(hdc, bounds, 12, fill, if marked { GOLD } else { BORDER }, 1);
            text_in_rect(
                hdc,
                rect(bounds.left + 14, bounds.top, 125, SLOT_H),
                &settings::slot_label(slot),
                body,
                TEXT,
                false,
            );
            text_in_rect(
                hdc,
                rect(bounds.right - 78, bounds.top, 66, SLOT_H),
                if filled { "已保存" } else { "空槽" },
                detail,
                if filled { SUCCESS } else { TEXT_DIM },
                true,
            );
        }
        for (index, action, label) in PLAYER_OUTFIT_BUTTONS {
            let target = player_outfit_action(action);
            paint_button(
                hdc,
                wardrobe_button_rect(index),
                label,
                detail,
                target.map_or(NO_HOVER, PanelTarget::motion),
                target.is_some(),
                action == PanelAction::ApplyPlayerOutfit,
                false,
            );
        }
        paint_button(
            hdc,
            wardrobe_button_rect(2),
            "导出配置",
            detail,
            PanelTarget::ConfigExport.motion(),
            true,
            false,
            false,
        );
        paint_button(
            hdc,
            wardrobe_button_rect(3),
            "导入最近",
            detail,
            PanelTarget::ConfigImport.motion(),
            settings::has_settings_backup(),
            false,
            true,
        );
        paint_panel_status(
            hdc,
            detail,
            "单击选槽 · 保存当前穿搭 · 双击已保存的套装可直接穿戴",
        );
    }
}

const PROFILE_BUTTON_LABELS: [&str; 6] = [
    "保存当前",
    "应用档案",
    "导出档案",
    "导入档案",
    "复制分享码",
    "粘贴分享码",
];

unsafe fn paint_profiles_page(hdc: HDC, title: HFONT, body: HFONT, small: HFONT, detail: HFONT) {
    let selected = selected_profile_index();
    let current = current_profile_index();
    unsafe {
        text_in_rect(
            hdc,
            rect(34, 16, 520, 40),
            "MANDYLOVE++ · 角色档案",
            title,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            rect(CONTENT_X, 88, 720, 34),
            "每个角色独立保存模型、体型、当前服装选择、套装库、收藏与最近记录。",
            detail,
            TEXT_MUTED,
            false,
        );
        for (index, &(_, label)) in crate::profiles::PROFILE_KEYS.iter().enumerate() {
            let bounds = profile_card_rect(index);
            let selected_card = index == selected;
            let is_current = Some(index) == current;
            let saved = profile_key_for_index(index)
                .is_some_and(|key| crate::profiles::has_profile_file(&key));
            let card_label = if index == 4 {
                profile_key_for_index(index).map_or_else(
                    || label.to_owned(),
                    |key| {
                        key.strip_prefix("custom-")
                            .map_or_else(|| label.to_owned(), |slot| format!("自定义槽 {slot}"))
                    },
                )
            } else {
                label.to_owned()
            };
            let (hover, press) = interaction_levels(PanelTarget::Profile(index).motion());
            let fill = if selected_card {
                mix_color(SURFACE_SELECTED, SURFACE_PRIMARY_HOVER, hover / 3)
            } else {
                mix_color(SURFACE, SURFACE_HOVER, hover)
            };
            let fill = mix_color(fill, INK_PRESSED, press / 5);
            round_rect_colored(
                hdc,
                bounds,
                14,
                fill,
                if selected_card { GOLD_BRIGHT } else { BORDER },
                if selected_card { 2 } else { 1 },
            );
            text_in_rect(
                hdc,
                rect(bounds.left + 12, bounds.top + 8, 112, 28),
                &card_label,
                body,
                TEXT,
                false,
            );
            text_in_rect(
                hdc,
                rect(bounds.left + 12, bounds.top + 40, 112, 20),
                if saved { "已保存" } else { "未保存" },
                detail,
                if saved { SUCCESS } else { TEXT_DIM },
                false,
            );
            text_in_rect(
                hdc,
                rect(bounds.left + 12, bounds.top + 63, 112, 20),
                if is_current {
                    "当前角色"
                } else {
                    "独立档案"
                },
                detail,
                if is_current { GOLD_BRIGHT } else { TEXT_MUTED },
                false,
            );
        }
        let info = rect(CONTENT_X, 244, CONTENT_RIGHT - CONTENT_X, 86);
        round_rect_colored(hdc, info, 14, SURFACE_ACTIVE, BORDER, 1);
        let (_, selected_label) = crate::profiles::PROFILE_KEYS[selected];
        let selected_key = profile_key_for_index(selected);
        text_in_rect(
            hdc,
            rect(CONTENT_X + 16, 250, 680, 28),
            &format!(
                "{} · {}",
                selected_label,
                if selected_key
                    .as_deref()
                    .is_some_and(|key| crate::profiles::has_profile_file(key))
                {
                    "已有独立档案"
                } else {
                    "尚未保存"
                }
            ),
            body,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            rect(CONTENT_X + 16, 282, 700, 38),
            "档案仅包含稳定模型/服装哈希，不包含游戏存档、账号或运行地址；导入会先校验，失败不改当前配置。",
            detail,
            TEXT_MUTED,
            false,
        );
        for (index, label) in PROFILE_BUTTON_LABELS.iter().enumerate() {
            let target = profile_button_target(index);
            paint_button(
                hdc,
                profile_button_rect(index),
                label,
                small,
                target.as_ref().map_or(NO_HOVER, |target| target.motion()),
                target.is_some(),
                index == 1,
                false,
            );
        }
        paint_panel_status(
            hdc,
            detail,
            "单击选择档案 · 双击已保存档案可直接应用 · 导出和分享码完全离线",
        );
    }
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
    let selected_action = selected_protagonist_action();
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
            left: CONTENT_X,
            top: 81,
            right: CONTENT_RIGHT,
            bottom: 112,
        };
        round_rect_colored(hdc, current_pill, 13, SURFACE_ACTIVE, BORDER, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: CONTENT_X + 14,
                top: 91,
                right: CONTENT_X + 24,
                bottom: 101,
            },
            SUCCESS,
        );
        text_in_rect(
            hdc,
            RECT {
                left: CONTENT_X + 34,
                top: 81,
                right: 545,
                bottom: 112,
            },
            &format!("当前模型 · {current_label}"),
            detail_font,
            TEXT,
            false,
        );
        text_in_rect(
            hdc,
            RECT {
                left: 560,
                top: 81,
                right: 911,
                bottom: 112,
            },
            &selected_action
                .and_then(PanelAction::character_name)
                .map_or_else(|| "点击卡片选择".into(), |name| format!("已选 · {name}")),
            detail_font,
            GOLD_BRIGHT,
            false,
        );

        let focus = selected_photo();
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
            let action_selected = selected_action == Some(action);
            let active = model_card_is_current(action, id, selected.id, selected_custom);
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
                Some(match action {
                    PanelAction::SelectPhoto(i) if !photos::recorded(i) => {
                        ("已选 · 空槽", GOLD_BRIGHT)
                    }
                    _ => ("已选", GOLD_BRIGHT),
                })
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
        let info = rect(CONTENT_X, MODEL_NAV_Y, 392, PAGE_NAV_H);
        round_rect_colored(hdc, info, 12, SURFACE, BORDER, 1);
        let description = if focus.is_some() {
            photos::describe()
        } else {
            "选空槽 → 查找 → 保存".to_owned()
        };
        text_in_rect(
            hdc,
            rect(CONTENT_X + 12, MODEL_NAV_Y, 368, PAGE_NAV_H),
            &description,
            detail_font,
            TEXT,
            false,
        );
        paint_pagination(hdc, PanelTab::Protagonist, detail_font);
        for (index, label) in PHOTO_BUTTONS.iter().enumerate() {
            let enabled = focus.is_some_and(|slot| photo_button_enabled(index, slot));
            paint_button(
                hdc,
                photo_button_rect(index),
                label,
                small_font,
                photo_motion(index),
                enabled,
                index == 2,
                index == 4,
            );
        }
        paint_button(
            hdc,
            restore_original_rect(),
            "完整恢复原版",
            small_font,
            action_motion(PanelAction::RestoreOriginal),
            true,
            true,
            false,
        );
        paint_button(
            hdc,
            diagnostics_rect(),
            "导出诊断",
            small_font,
            action_motion(PanelAction::ExportDiagnostics),
            true,
            false,
            false,
        );
        paint_button(
            hdc,
            model_apply_rect(),
            "应用所选模型",
            small_font,
            MODEL_APPLY_MOTION,
            selected_model_to_apply().is_some(),
            true,
            false,
        );
        paint_button(
            hdc,
            model_close_rect(),
            "关闭面板",
            small_font,
            PanelTarget::Close.motion(),
            true,
            false,
            false,
        );
        paint_panel_status(hdc, detail_font, "单击选中 · 双击切换 · 滚轮翻页");
    }
}

unsafe fn paint_key_hint(
    hdc: HDC,
    x: i32,
    y: i32,
    key: &str,
    label: &str,
    key_font: HFONT,
    label_font: HFONT,
) -> i32 {
    let glyph_width = |value: &str, cjk_width: i32, narrow_width: i32| {
        value
            .chars()
            .map(|ch| {
                let cjk = matches!(
                    ch as u32,
                    0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
                );
                if cjk {
                    cjk_width
                } else {
                    narrow_width
                }
            })
            .sum::<i32>()
    };
    let key_width = (glyph_width(key, 10, 7) + 10).max(24);
    let label_width = glyph_width(label, 13, 7).max(24);
    let bounds = rect(x, y, key_width, 22);
    unsafe {
        text_in_rect_raw(hdc, bounds, key, key_font, GOLD_BRIGHT, true);
        text_in_rect_raw(
            hdc,
            rect(x + key_width + 4, y - 1, label_width + 4, 24),
            label,
            label_font,
            TEXT_MUTED,
            false,
        );
    }
    key_width + 4 + label_width + 16
}

unsafe fn paint_compact(hwnd: HWND) {
    let (frame, hdc) = unsafe { BufferedPaint::begin(hwnd, COMPACT_WIDTH, COMPACT_HEIGHT) };
    let title_font = unsafe { make_font(18, FW_BOLD) };
    let context_font = unsafe { make_font(13, FW_BOLD) };
    let tab_font = unsafe { make_font(12, FW_SEMIBOLD) };
    let body_font = unsafe { make_font(15, FW_SEMIBOLD) };
    let focus_font = unsafe { make_font(15, FW_BOLD) };
    let status_font = unsafe { make_font(13, FW_SEMIBOLD) };
    let detail_font = unsafe { make_font(12, FW_NORMAL) };
    let items = compact_items();
    let focus = compact_focus_index(&items);
    let window_start = compact_window_start(focus, items.len());
    let tab = panel_tab();
    let (current_page, pages) = page_position(tab);
    let english = settings::ui_is_english();
    let section_label = if compact_section() == CompactSection::ModelsManage {
        selected_photo().map_or_else(
            || {
                if english {
                    "Slot Management · No slot selected".to_owned()
                } else {
                    "应用与槽位管理 · 未选槽位".to_owned()
                }
            },
            |slot| {
                if english {
                    format!("Slot Management · Slot {}", slot + 1)
                } else {
                    format!("应用与槽位管理 · 槽 {}", slot + 1)
                }
            },
        )
    } else if compact_section() == CompactSection::MixCatalog {
        let part = localize_ui(selected_part().label());
        if english {
            format!("Mix Outfits · {part}")
        } else {
            format!("可混搭服装 · {part}")
        }
    } else {
        compact_section_label(compact_section()).to_owned()
    };
    let screen_alpha = screen_transition();
    let focus_alpha = selection_transition();
    unsafe {
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        SetBkMode(hdc, TRANSPARENT as i32);
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: COMPACT_WIDTH,
                bottom: COMPACT_HEIGHT,
            },
            COMPACT_BG_TOP,
            COMPACT_BG_BOTTOM,
        );
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 2,
                top: 2,
                right: COMPACT_WIDTH - 2,
                bottom: 50,
            },
            COMPACT_HEADER_TOP,
            COMPACT_HEADER_BOTTOM,
        );
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 14,
                top: 49,
                right: COMPACT_WIDTH - 14,
                bottom: 50,
            },
            COMPACT_INNER_BORDER,
            COMPACT_INNER_BORDER,
        );
        fill_vertical_gradient(hdc, rect(14, 12, 3, 24), GOLD, GOLD_BRIGHT);
        text_in_rect_raw(
            hdc,
            rect(27, 8, 280, 32),
            "MANDY'S CHARACTER STUDIO",
            title_font,
            TEXT,
            false,
        );
        let (lang_hover, _) = interaction_levels(PanelTarget::Language.motion());
        text_in_rect_raw(
            hdc,
            compact_language_rect(),
            if english { "中文" } else { "EN" },
            detail_font,
            mix_color(TEXT_MUTED, GOLD_BRIGHT, lang_hover),
            true,
        );

        fill_vertical_gradient(
            hdc,
            RECT {
                left: 14,
                top: 80,
                right: COMPACT_WIDTH - 14,
                bottom: 81,
            },
            COMPACT_DIVIDER,
            COMPACT_DIVIDER,
        );
        for (candidate, _) in PANEL_TABS {
            let bounds = compact_tab_rect(candidate);
            let selected = candidate == tab;
            let (hover, _) = interaction_levels(PanelTarget::Tab(candidate).motion());
            text_in_rect_raw(
                hdc,
                bounds,
                compact_tab_label(candidate),
                tab_font,
                if selected {
                    mix_color(GOLD, GOLD_BRIGHT, hover / 2)
                } else {
                    mix_color(TEXT_MUTED, TEXT, hover)
                },
                true,
            );
            if selected {
                let indicator = if english { 28 } else { 22 };
                let center = (bounds.left + bounds.right) / 2;
                fill_vertical_gradient(
                    hdc,
                    rect(center - indicator / 2, 77, indicator, 3),
                    GOLD,
                    GOLD_BRIGHT,
                );
            }
        }
        text_in_rect(
            hdc,
            rect(18, 84, 310, 27),
            &section_label,
            context_font,
            mix_color(COMPACT_BG_BOTTOM, GOLD, screen_alpha),
            false,
        );
        text_in_rect_right_raw(
            hdc,
            rect(338, 84, 74, 27),
            &format!("{}/{}", current_page + 1, pages),
            detail_font,
            mix_color(COMPACT_BG_BOTTOM, TEXT_MUTED, screen_alpha),
        );
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 14,
                top: 113,
                right: COMPACT_WIDTH - 14,
                bottom: 114,
            },
            COMPACT_DIVIDER,
            COMPACT_DIVIDER,
        );

        for visible in 0..COMPACT_VISIBLE_ROWS {
            let index = window_start + visible;
            let Some(item) = items.get(index) else {
                break;
            };
            let bounds = compact_row_rect(visible);
            let selected = index == focus;
            let (hover, press) = if item.enabled {
                interaction_levels(item.target.motion())
            } else {
                (0, 0)
            };
            let selected_surface =
                mix_color(COMPACT_ROW_SELECTED, COMPACT_ROW_SELECTED_HOVER, hover / 3);
            let row_surface = if selected {
                let focus_fill = mix_color(COMPACT_LIST_BG, selected_surface, focus_alpha);
                mix_color(focus_fill, INK_PRESSED, press / 6)
            } else if hover > 0 && item.enabled {
                mix_color(COMPACT_LIST_BG, COMPACT_ROW_HOVER, hover)
            } else {
                COMPACT_LIST_BG
            };
            if selected {
                round_rect_colored(hdc, bounds, 6, row_surface, NO_BORDER, 1);
                let bar_height = 16 + i32::from(focus_alpha) * 6 / 255;
                round_rect_colored(
                    hdc,
                    rect(
                        bounds.left + 5,
                        bounds.top + (bounds.bottom - bounds.top - bar_height) / 2,
                        4,
                        bar_height,
                    ),
                    2,
                    mix_color(GOLD_DIM, GOLD_BRIGHT, focus_alpha),
                    NO_BORDER,
                    1,
                );
            } else if hover > 0 && item.enabled {
                round_rect_colored(hdc, bounds, 6, row_surface, NO_BORDER, 1);
            }

            let icon_color = if !item.enabled {
                TEXT_DIM
            } else if item.danger {
                ROSE
            } else if selected {
                mix_color(GOLD, GOLD_BRIGHT, focus_alpha)
            } else {
                mix_color(TEXT_MUTED, GOLD, hover)
            };
            draw_compact_icon(
                hdc,
                rect(bounds.left + 13, bounds.top + 9, 18, 18),
                compact_icon_for(item.target),
                mix_color(COMPACT_BG_BOTTOM, icon_color, screen_alpha),
                row_surface,
            );

            let title_left = if let Some(saved) = item.status_dot {
                round_rect_colored(
                    hdc,
                    rect(
                        bounds.left + 33,
                        bounds.top + (bounds.bottom - bounds.top - 7) / 2,
                        7,
                        7,
                    ),
                    3,
                    if saved { SUCCESS } else { ROSE },
                    NO_BORDER,
                    1,
                );
                bounds.left + 45
            } else {
                bounds.left + 40
            };
            let title_right = bounds.left + 250;
            let title_color = if !item.enabled {
                TEXT_DIM
            } else if selected {
                mix_color(TEXT, GOLD_BRIGHT, focus_alpha)
            } else {
                TEXT
            };
            text_in_rect(
                hdc,
                RECT {
                    left: title_left,
                    top: bounds.top,
                    right: title_right,
                    bottom: bounds.bottom,
                },
                &item.title,
                if selected { focus_font } else { body_font },
                mix_color(COMPACT_BG_BOTTOM, title_color, screen_alpha),
                false,
            );
            let detail_color = if !item.enabled {
                TEXT_DIM
            } else if item.danger {
                ROSE
            } else if selected {
                mix_color(GOLD, GOLD_BRIGHT, focus_alpha)
            } else if item.active {
                SUCCESS
            } else {
                TEXT_MUTED
            };
            text_in_rect_right(
                hdc,
                RECT {
                    left: title_right + 2,
                    top: bounds.top,
                    right: bounds.right - 10,
                    bottom: bounds.bottom,
                },
                &item.detail,
                detail_font,
                mix_color(COMPACT_BG_BOTTOM, detail_color, screen_alpha),
            );
        }

        if items.len() > COMPACT_VISIBLE_ROWS {
            let track_top = COMPACT_LIST_Y;
            let track_bottom = compact_row_rect(COMPACT_VISIBLE_ROWS - 1).bottom;
            let track_height = track_bottom - track_top;
            let thumb_height =
                (track_height * COMPACT_VISIBLE_ROWS as i32 / items.len() as i32).max(24);
            let max_start = items.len() - COMPACT_VISIBLE_ROWS;
            let thumb_top = track_top
                + if max_start == 0 {
                    0
                } else {
                    (track_height - thumb_height) * window_start as i32 / max_start as i32
                };
            fill_vertical_gradient(
                hdc,
                RECT {
                    left: COMPACT_WIDTH - 14,
                    top: track_top,
                    right: COMPACT_WIDTH - 11,
                    bottom: track_bottom,
                },
                COMPACT_DIVIDER,
                COMPACT_DIVIDER,
            );
            fill_vertical_gradient(
                hdc,
                RECT {
                    left: COMPACT_WIDTH - 14,
                    top: thumb_top,
                    right: COMPACT_WIDTH - 11,
                    bottom: thumb_top + thumb_height,
                },
                GOLD,
                GOLD_DIM,
            );
        }

        fill_vertical_gradient(
            hdc,
            RECT {
                left: 14,
                top: 522,
                right: COMPACT_WIDTH - 14,
                bottom: 523,
            },
            COMPACT_INNER_BORDER,
            COMPACT_INNER_BORDER,
        );
        let status = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let fallback = items.get(focus).map_or_else(
            || "列表为空".to_string(),
            |item| {
                if item.detail.is_empty() {
                    item.title.clone()
                } else {
                    format!("{} · {}", item.title, item.detail)
                }
            },
        );
        text_in_rect(
            hdc,
            rect(18, 530, COMPACT_WIDTH - 36, 30),
            if status.is_empty() {
                &fallback
            } else {
                &status
            },
            status_font,
            if status.is_empty() { TEXT } else { GOLD_BRIGHT },
            false,
        );
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 18,
                top: 566,
                right: COMPACT_WIDTH - 18,
                bottom: 567,
            },
            COMPACT_DIVIDER,
            COMPACT_DIVIDER,
        );

        let mut hint_x = 18;
        hint_x += paint_key_hint(
            hdc,
            hint_x,
            574,
            "↑↓",
            if english { "Select" } else { "选择" },
            detail_font,
            detail_font,
        );
        hint_x += paint_key_hint(
            hdc,
            hint_x,
            574,
            "←→",
            if english { "Category" } else { "分类" },
            detail_font,
            detail_font,
        );
        let _ = paint_key_hint(
            hdc,
            hint_x,
            574,
            if english { "Wheel" } else { "滚轮" },
            if english { "Page" } else { "翻页" },
            detail_font,
            detail_font,
        );

        let gamepad = active_gamepad_prompts();
        let confirm_key = format!("Enter / {}", gamepad.confirm);
        let cancel_key = format!("Esc / {}", gamepad.back);
        let favorite_key = format!("F / {}", gamepad.favorite);
        let mut hint_x = 18;
        hint_x += paint_key_hint(
            hdc,
            hint_x,
            600,
            &confirm_key,
            if english { "Apply" } else { "应用" },
            detail_font,
            detail_font,
        );
        hint_x += paint_key_hint(
            hdc,
            hint_x,
            600,
            &cancel_key,
            if english { "Close" } else { "关闭" },
            detail_font,
            detail_font,
        );
        hint_x += paint_key_hint(
            hdc,
            hint_x,
            600,
            "=",
            if english { "Panel" } else { "面板" },
            detail_font,
            detail_font,
        );
        let _ = paint_key_hint(
            hdc,
            hint_x,
            600,
            &favorite_key,
            if english { "Fav" } else { "收藏" },
            detail_font,
            detail_font,
        );
        let mut hint_x = 18;
        hint_x += paint_key_hint(
            hdc,
            hint_x,
            626,
            "-",
            "语言 / Language",
            detail_font,
            detail_font,
        );
        let _ = paint_key_hint(
            hdc,
            hint_x + 8,
            626,
            gamepad.open,
            if english { "Gamepad" } else { "手柄面板" },
            detail_font,
            detail_font,
        );
        stroke_round_rect(
            hdc,
            rect(1, 1, COMPACT_WIDTH - 2, COMPACT_HEIGHT - 2),
            19,
            COMPACT_OUTER_BORDER,
            2,
        );

        DeleteObject(title_font);
        DeleteObject(context_font);
        DeleteObject(tab_font);
        DeleteObject(body_font);
        DeleteObject(focus_font);
        DeleteObject(status_font);
        DeleteObject(detail_font);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
    }
    unsafe { frame.finish() };
}

fn wheel_polar_point(layout: WheelLayout, radius: f32, angle_degrees: f32) -> POINT {
    let radians = angle_degrees.to_radians();
    POINT {
        x: layout.center_x + (radius * radians.cos()).round() as i32,
        y: layout.center_y + (radius * radians.sin()).round() as i32,
    }
}

fn wheel_segment_points(
    layout: WheelLayout,
    inner_radius: i32,
    outer_radius: i32,
    start_degrees: f32,
    end_degrees: f32,
) -> Vec<POINT> {
    let steps = (((end_degrees - start_degrees).abs() / 4.0).ceil() as usize).max(6);
    let mut points = Vec::with_capacity(steps * 2 + 2);
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        points.push(wheel_polar_point(
            layout,
            outer_radius as f32,
            start_degrees + (end_degrees - start_degrees) * t,
        ));
    }
    for step in (0..=steps).rev() {
        let t = step as f32 / steps as f32;
        points.push(wheel_polar_point(
            layout,
            inner_radius as f32,
            start_degrees + (end_degrees - start_degrees) * t,
        ));
    }
    points
}

unsafe fn paint_wheel_segment(
    hdc: HDC,
    layout: WheelLayout,
    inner_radius: i32,
    outer_radius: i32,
    start_degrees: f32,
    end_degrees: f32,
    fill: u32,
    border: u32,
) {
    let mut points = wheel_segment_points(
        layout,
        inner_radius,
        outer_radius,
        start_degrees,
        end_degrees,
    );
    unsafe {
        SetDCBrushColor(hdc, fill);
        SetDCPenColor(hdc, fill);
        Polygon(hdc, points.as_ptr(), points.len() as i32);
        if border != NO_BORDER {
            let pen = CreatePen(PS_SOLID, 2, border);
            if !pen.is_null() {
                let old = SelectObject(hdc, pen);
                MoveToEx(hdc, points[0].x, points[0].y, std::ptr::null_mut());
                for point in points.iter().skip(1) {
                    LineTo(hdc, point.x, point.y);
                }
                LineTo(hdc, points[0].x, points[0].y);
                SelectObject(hdc, old);
                DeleteObject(pen);
            }
        }
        points.clear();
    }
}

unsafe fn paint_glass_panel(
    hdc: HDC,
    bounds: RECT,
    radius: i32,
    fill: u32,
    border: u32,
    highlight: u32,
) {
    unsafe {
        round_rect_colored(hdc, bounds, radius, fill, border, 1);
        let top = bounds.top + 3;
        let bottom = (bounds.top + 5).min(bounds.bottom - 2);
        if bounds.right - bounds.left > radius * 2 + 20 && bottom > top {
            fill_vertical_gradient(
                hdc,
                RECT {
                    left: bounds.left + radius,
                    top,
                    right: bounds.right - radius,
                    bottom,
                },
                highlight,
                fill,
            );
        }
    }
}

unsafe fn paint_wheel(hwnd: HWND) {
    let layout = current_wheel_layout();
    let (frame, hdc) = unsafe { BufferedPaint::begin(hwnd, layout.width, layout.height) };
    let title_size = ((layout.ring_outer_radius as f32 / 22.0).round() as i32).clamp(18, 32);
    let detail_size = (title_size - 5).max(11);
    let center_size = ((layout.hub_radius as f32 / 7.0).round() as i32).clamp(24, 46);
    let title_font = unsafe { make_font(title_size, FW_BOLD) };
    let detail_font = unsafe { make_font(detail_size, FW_NORMAL) };
    let center_font = unsafe { make_font(center_size, FW_BOLD) };
    let status_font = unsafe { make_font(12, FW_SEMIBOLD) };
    let hint_font = unsafe { make_font(12, FW_SEMIBOLD) };
    let items = wheel_items();
    let focus = compact_focus_index(&items);
    let start = wheel_window_start(focus, items.len());
    let visible = wheel_visible_count(start, items.len());
    let english = settings::ui_is_english();
    let focus_alpha = selection_transition();
    unsafe {
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        SetBkMode(hdc, TRANSPARENT as i32);
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: layout.width,
                bottom: layout.height,
            },
            WHEEL_KEY_COLOR,
            WHEEL_KEY_COLOR,
        );

        if visible > 0 {
            let step = 360.0 / visible as f32;
            for local in 0..visible {
                let index = start + local;
                let Some(item) = items.get(index) else {
                    break;
                };
                let selected = index == focus;
                let (hover, press) = if item.enabled {
                    interaction_levels(item.target.motion())
                } else {
                    (0, 0)
                };
                let center_angle = -90.0 + local as f32 * step;
                let fill = if selected {
                    let selected_fill =
                        mix_color(WHEEL_GLASS_RING_ACTIVE, COMPACT_ROW_SELECTED, focus_alpha);
                    mix_color(selected_fill, INK_PRESSED, press / 7)
                } else {
                    let base = if local % 2 == 0 {
                        WHEEL_GLASS_RING
                    } else {
                        WHEEL_GLASS_RING_ALT
                    };
                    if hover > 0 && item.enabled {
                        mix_color(base, WHEEL_GLASS_RING_HOVER, hover)
                    } else {
                        base
                    }
                };
                let border = if !item.enabled {
                    WHEEL_GLASS_BORDER
                } else if selected {
                    mix_color(GOLD_DIM, GOLD_BRIGHT, focus_alpha)
                } else if item.danger {
                    ROSE
                } else if hover > 0 {
                    WHEEL_GLASS_BORDER_ACTIVE
                } else {
                    WHEEL_GLASS_BORDER
                };
                paint_wheel_segment(
                    hdc,
                    layout,
                    layout.ring_inner_radius,
                    layout.ring_outer_radius,
                    center_angle - step / 2.0 + WHEEL_GAP_DEGREES / 2.0,
                    center_angle + step / 2.0 - WHEEL_GAP_DEGREES / 2.0,
                    fill,
                    border,
                );

                let label_radius =
                    (layout.ring_inner_radius + layout.ring_outer_radius) as f32 / 2.0;
                let label_point = wheel_polar_point(layout, label_radius, center_angle);
                let chord_width =
                    2.0 * label_radius * (((step - WHEEL_GAP_DEGREES) / 2.0).to_radians().sin());
                let label_width = ((chord_width as i32) - 24).clamp(140, 310);
                let title_color = if !item.enabled {
                    TEXT_DIM
                } else if selected {
                    mix_color(TEXT, GOLD_BRIGHT, focus_alpha)
                } else {
                    mix_color(TEXT_MUTED, TEXT, hover)
                };
                if let Some(saved) = item.status_dot {
                    round_rect_colored(
                        hdc,
                        rect(label_point.x - 3, label_point.y - title_size - 9, 7, 7),
                        3,
                        if saved { SUCCESS } else { ROSE },
                        NO_BORDER,
                        1,
                    );
                }
                text_in_rect(
                    hdc,
                    rect(
                        label_point.x - label_width / 2,
                        label_point.y - title_size - 4,
                        label_width,
                        title_size + 12,
                    ),
                    &item.title,
                    title_font,
                    title_color,
                    true,
                );
                if !item.detail.is_empty() {
                    let detail_color = if !item.enabled {
                        TEXT_DIM
                    } else if item.danger {
                        ROSE
                    } else if selected {
                        mix_color(GOLD, GOLD_BRIGHT, focus_alpha)
                    } else if item.active {
                        SUCCESS
                    } else {
                        TEXT_MUTED
                    };
                    text_in_rect(
                        hdc,
                        rect(
                            label_point.x - label_width / 2,
                            label_point.y + 17,
                            label_width,
                            detail_size + 8,
                        ),
                        &item.detail,
                        detail_font,
                        detail_color,
                        true,
                    );
                }
            }
        }

        let hub = rect(
            layout.center_x - layout.hub_radius,
            layout.center_y - layout.hub_radius,
            layout.hub_radius * 2,
            layout.hub_radius * 2,
        );
        round_rect_colored(
            hdc,
            hub,
            layout.hub_radius,
            WHEEL_GLASS_HUB,
            WHEEL_GLASS_BORDER,
            2,
        );
        let center_title = if WHEEL_ROOT.load(Relaxed) {
            items.get(focus).map_or_else(
                || compact_tab_label(panel_tab()).to_owned(),
                |item| item.title.clone(),
            )
        } else {
            compact_tab_label(panel_tab()).to_owned()
        };
        text_in_rect(
            hdc,
            rect(
                layout.center_x - layout.hub_radius + 28,
                layout.center_y - center_size,
                layout.hub_radius * 2 - 56,
                center_size * 2,
            ),
            &center_title,
            center_font,
            TEXT,
            true,
        );

        let hint_panel = wheel_hint_panel_rect(layout);
        paint_glass_panel(
            hdc,
            hint_panel,
            16,
            WHEEL_GLASS_PANEL,
            WHEEL_GLASS_BORDER,
            mix_color(WHEEL_GLASS_PANEL, WHEEL_GLASS_HIGHLIGHT, 54),
        );
        let status = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !status.is_empty() {
            text_in_rect(
                hdc,
                rect(
                    hint_panel.left + 16,
                    hint_panel.top + 10,
                    WHEEL_HINT_W - 32,
                    21,
                ),
                &status,
                status_font,
                TEXT,
                false,
            );
        }
        let gamepad = active_gamepad_prompts();
        let hints: [String; 3] = if WHEEL_ROOT.load(Relaxed) {
            if english {
                [
                    "D-Pad / Stick / Wheel: Choose a wheel".to_owned(),
                    format!(
                        "Enter / {}: Open · Esc / {}: Close",
                        gamepad.confirm, gamepad.back
                    ),
                    format!(
                        "{} · {}: Favorite · {}: Open",
                        gamepad.device, gamepad.favorite, gamepad.open
                    ),
                ]
            } else {
                [
                    "十字键 / 摇杆 / 滚轮：选择功能轮盘".to_owned(),
                    format!(
                        "Enter / {} 进入 · Esc / {} 关闭",
                        gamepad.confirm, gamepad.back
                    ),
                    format!(
                        "{} · {} 收藏 · {} 打开",
                        gamepad.device, gamepad.favorite, gamepad.open
                    ),
                ]
            }
        } else if english {
            [
                "D-Pad / Stick / Wheel: Switch entries".to_owned(),
                format!(
                    "Enter / {}: Confirm · Esc / {}: Wheel menu",
                    gamepad.confirm, gamepad.back
                ),
                format!(
                    "{} · {}: Favorite · =: Close",
                    gamepad.device, gamepad.favorite
                ),
            ]
        } else {
            [
                "十字键 / 摇杆 / 滚轮：切换项目".to_owned(),
                format!(
                    "Enter / {} 确认 · Esc / {} 选盘",
                    gamepad.confirm, gamepad.back
                ),
                format!("{} · {} 收藏 · = 关闭", gamepad.device, gamepad.favorite),
            ]
        };
        for (index, hint) in hints.into_iter().enumerate() {
            text_in_rect(
                hdc,
                rect(
                    hint_panel.left + 16,
                    hint_panel.top + 36 + index as i32 * 20,
                    WHEEL_HINT_W - 32,
                    20,
                ),
                &hint,
                hint_font,
                if index == 0 { TEXT_MUTED } else { TEXT },
                false,
            );
        }

        DeleteObject(title_font);
        DeleteObject(detail_font);
        DeleteObject(center_font);
        DeleteObject(status_font);
        DeleteObject(hint_font);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
    }
    unsafe { frame.finish() };
}

#[cfg(any())]
unsafe fn paint_wheel_hybrid_legacy(hwnd: HWND) {
    let (frame, hdc) = unsafe { BufferedPaint::begin(hwnd, WHEEL_WIDTH, WHEEL_HEIGHT) };
    let title_font = unsafe { make_font(25, FW_BOLD) };
    let tab_font = unsafe { make_font(17, FW_SEMIBOLD) };
    let body_font = unsafe { make_font(14, FW_SEMIBOLD) };
    let focus_font = unsafe { make_font(15, FW_BOLD) };
    let status_font = unsafe { make_font(11, FW_SEMIBOLD) };
    let detail_font = unsafe { make_font(12, FW_NORMAL) };
    let hint_font = unsafe { make_font(11, FW_SEMIBOLD) };
    let items = compact_items();
    let focus = compact_focus_index(&items);
    let window_start = wheel_window_start(focus, items.len());
    let tab = panel_tab();
    let english = settings::ui_is_english();
    let screen_alpha = screen_transition();
    let focus_alpha = selection_transition();
    unsafe {
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        SetBkMode(hdc, TRANSPARENT as i32);
        fill_vertical_gradient(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: WHEEL_WIDTH,
                bottom: WHEEL_HEIGHT,
            },
            WHEEL_GLASS_TOP,
            WHEEL_GLASS_BOTTOM,
        );

        // A single ring of five very large targets replaces the old nested item ring.
        let ring_shadow = WHEEL_TAB_OUTER_RADIUS + 10;
        round_rect_colored(
            hdc,
            rect(
                WHEEL_CENTER_X - ring_shadow,
                WHEEL_CENTER_Y - ring_shadow,
                ring_shadow * 2,
                ring_shadow * 2,
            ),
            ring_shadow,
            mix_color(WHEEL_GLASS_BOTTOM, INK_PRESSED, 60),
            NO_BORDER,
            1,
        );
        let tab_step = 360.0 / WHEEL_TABS.len() as f32;
        for (index, (candidate, _)) in WHEEL_TABS.iter().enumerate() {
            let center_angle = -90.0 + index as f32 * tab_step;
            let selected = *candidate == tab;
            let (hover, _) = interaction_levels(PanelTarget::Tab(*candidate).motion());
            let fill = if selected {
                mix_color(WHEEL_GLASS_RING_ACTIVE, WHEEL_GLASS_RING_HOVER, hover / 3)
            } else if hover > 0 {
                mix_color(
                    if index % 2 == 0 {
                        WHEEL_GLASS_RING
                    } else {
                        WHEEL_GLASS_RING_ALT
                    },
                    WHEEL_GLASS_RING_HOVER,
                    hover,
                )
            } else {
                if index % 2 == 0 {
                    WHEEL_GLASS_RING
                } else {
                    WHEEL_GLASS_RING_ALT
                }
            };
            paint_wheel_segment(
                hdc,
                WHEEL_TAB_INNER_RADIUS,
                WHEEL_TAB_OUTER_RADIUS,
                center_angle - tab_step / 2.0 + 1.2,
                center_angle + tab_step / 2.0 - 1.2,
                fill,
                if selected {
                    mix_color(WHEEL_GLASS_BORDER_ACTIVE, TEXT, hover / 2)
                } else {
                    WHEEL_GLASS_BORDER
                },
            );
            let label_point = wheel_polar_point(
                (WHEEL_TAB_INNER_RADIUS + WHEEL_TAB_OUTER_RADIUS) as f32 / 2.0,
                center_angle,
            );
            text_in_rect(
                hdc,
                rect(label_point.x - 52, label_point.y - 18, 104, 36),
                compact_tab_label(*candidate),
                tab_font,
                if selected {
                    mix_color(TEXT, WHEEL_GLASS_HIGHLIGHT, focus_alpha)
                } else {
                    mix_color(TEXT_MUTED, TEXT, hover)
                },
                true,
            );
        }

        let hub = rect(
            WHEEL_CENTER_X - WHEEL_HUB_RADIUS,
            WHEEL_CENTER_Y - WHEEL_HUB_RADIUS,
            WHEEL_HUB_RADIUS * 2,
            WHEEL_HUB_RADIUS * 2,
        );
        round_rect_colored(
            hdc,
            hub,
            WHEEL_HUB_RADIUS,
            WHEEL_GLASS_HUB,
            WHEEL_GLASS_BORDER,
            2,
        );
        fill_vertical_gradient(
            hdc,
            rect(WHEEL_CENTER_X - 82, WHEEL_CENTER_Y - 103, 164, 2),
            mix_color(WHEEL_GLASS_HUB, WHEEL_GLASS_HIGHLIGHT, 150),
            WHEEL_GLASS_HUB,
        );
        text_in_rect(
            hdc,
            rect(WHEEL_CENTER_X - 116, WHEEL_CENTER_Y - 28, 232, 56),
            compact_tab_label(tab),
            title_font,
            mix_color(TEXT_MUTED, TEXT, screen_alpha),
            true,
        );

        let list_panel = wheel_list_panel_rect();
        paint_glass_panel(
            hdc,
            list_panel,
            18,
            WHEEL_GLASS_PANEL,
            WHEEL_GLASS_BORDER,
            mix_color(WHEEL_GLASS_PANEL, WHEEL_GLASS_HIGHLIGHT, 44),
        );
        let visible = WHEEL_VISIBLE_ITEMS.min(items.len());
        for local in 0..visible {
            let index = window_start + local;
            let Some(item) = items.get(index) else {
                break;
            };
            let bounds = wheel_list_row_rect(local);
            let selected = index == focus;
            let (hover, press) = if item.enabled {
                interaction_levels(item.target.motion())
            } else {
                (0, 0)
            };
            let row_fill = if selected {
                let focus_fill = mix_color(WHEEL_GLASS_ROW, COMPACT_ROW_SELECTED, focus_alpha);
                mix_color(focus_fill, INK_PRESSED, press / 7)
            } else if hover > 0 && item.enabled {
                mix_color(WHEEL_GLASS_ROW, WHEEL_GLASS_ROW_HOVER, hover)
            } else {
                WHEEL_GLASS_ROW
            };
            let row_border = if selected {
                mix_color(GOLD_DIM, GOLD_BRIGHT, focus_alpha)
            } else if item.danger {
                ROSE
            } else if hover > 0 && item.enabled {
                WHEEL_GLASS_BORDER_ACTIVE
            } else {
                mix_color(WHEEL_GLASS_PANEL, WHEEL_GLASS_BORDER, 96)
            };
            round_rect_colored(
                hdc,
                bounds,
                10,
                row_fill,
                row_border,
                if selected { 2 } else { 1 },
            );
            if selected {
                let bar_height = 20 + i32::from(focus_alpha) * 6 / 255;
                round_rect_colored(
                    hdc,
                    rect(
                        bounds.left + 7,
                        bounds.top + (bounds.bottom - bounds.top - bar_height) / 2,
                        4,
                        bar_height,
                    ),
                    2,
                    mix_color(GOLD_DIM, GOLD_BRIGHT, focus_alpha),
                    NO_BORDER,
                    1,
                );
            }
            let icon_color = if !item.enabled {
                TEXT_DIM
            } else if item.danger {
                ROSE
            } else if selected {
                mix_color(GOLD, GOLD_BRIGHT, focus_alpha)
            } else {
                mix_color(TEXT_MUTED, WHEEL_GLASS_HIGHLIGHT, hover)
            };
            draw_compact_icon(
                hdc,
                rect(bounds.left + 16, bounds.top + 15, 18, 18),
                compact_icon_for(item.target),
                icon_color,
                row_fill,
            );
            let title_left = if let Some(saved) = item.status_dot {
                round_rect_colored(
                    hdc,
                    rect(
                        bounds.left + 38,
                        bounds.top + (bounds.bottom - bounds.top - 7) / 2,
                        7,
                        7,
                    ),
                    3,
                    if saved { SUCCESS } else { ROSE },
                    NO_BORDER,
                    1,
                );
                bounds.left + 50
            } else {
                bounds.left + 44
            };
            let title_right = bounds.left + 245;
            let title_color = if !item.enabled {
                TEXT_DIM
            } else if selected {
                mix_color(TEXT, GOLD_BRIGHT, focus_alpha)
            } else {
                mix_color(TEXT_MUTED, TEXT, hover)
            };
            text_in_rect(
                hdc,
                RECT {
                    left: title_left,
                    top: bounds.top,
                    right: title_right,
                    bottom: bounds.bottom,
                },
                &item.title,
                if selected { focus_font } else { body_font },
                title_color,
                false,
            );
            let detail_color = if !item.enabled {
                TEXT_DIM
            } else if item.danger {
                ROSE
            } else if selected {
                mix_color(GOLD, GOLD_BRIGHT, focus_alpha)
            } else if item.active {
                SUCCESS
            } else {
                TEXT_MUTED
            };
            text_in_rect_right(
                hdc,
                RECT {
                    left: title_right + 4,
                    top: bounds.top,
                    right: bounds.right - 12,
                    bottom: bounds.bottom,
                },
                &item.detail,
                detail_font,
                detail_color,
            );
        }
        if items.len() > WHEEL_VISIBLE_ITEMS {
            let track_top = WHEEL_LIST_Y + 16;
            let track_bottom = wheel_list_row_rect(WHEEL_VISIBLE_ITEMS - 1).bottom;
            let track_height = track_bottom - track_top;
            let thumb_height =
                (track_height * WHEEL_VISIBLE_ITEMS as i32 / items.len() as i32).max(26);
            let max_start = items.len() - WHEEL_VISIBLE_ITEMS;
            let thumb_top = track_top
                + if max_start == 0 {
                    0
                } else {
                    (track_height - thumb_height) * window_start as i32 / max_start as i32
                };
            fill_vertical_gradient(
                hdc,
                rect(WHEEL_LIST_X + WHEEL_LIST_W - 8, track_top, 2, track_height),
                mix_color(WHEEL_GLASS_PANEL, WHEEL_GLASS_BORDER, 70),
                mix_color(WHEEL_GLASS_PANEL, WHEEL_GLASS_BORDER, 70),
            );
            fill_vertical_gradient(
                hdc,
                rect(WHEEL_LIST_X + WHEEL_LIST_W - 8, thumb_top, 2, thumb_height),
                WHEEL_GLASS_HIGHLIGHT,
                WHEEL_GLASS_BORDER_ACTIVE,
            );
        }

        let hint_panel = wheel_hint_panel_rect();
        paint_glass_panel(
            hdc,
            hint_panel,
            16,
            WHEEL_GLASS_PANEL,
            WHEEL_GLASS_BORDER,
            mix_color(WHEEL_GLASS_PANEL, WHEEL_GLASS_HIGHLIGHT, 52),
        );
        let status = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !status.is_empty() {
            text_in_rect(
                hdc,
                rect(WHEEL_HINT_X + 14, WHEEL_HINT_Y + 9, WHEEL_HINT_W - 28, 20),
                &status,
                status_font,
                TEXT,
                false,
            );
        }
        let hint_1 = if english {
            "↑↓ Select · Wheel Browse · ←→ Category"
        } else {
            "↑↓ 选择 · 滚轮浏览 · ←→ 分类"
        };
        let hint_2 = if english {
            "Enter/A Apply · Esc/B Close · F/X Fav · - Language"
        } else {
            "Enter/A 应用 · Esc/B 关闭 · F/X 收藏 · - 语言"
        };
        let hint_3 = if english {
            "= Close · L1+L2+A Open Gamepad Panel"
        } else {
            "= 关闭 · L1+L2+A 手柄开关面板"
        };
        for (index, hint) in [hint_1, hint_2, hint_3].into_iter().enumerate() {
            text_in_rect(
                hdc,
                rect(
                    WHEEL_HINT_X + 14,
                    WHEEL_HINT_Y + 31 + index as i32 * 18,
                    WHEEL_HINT_W - 28,
                    18,
                ),
                hint,
                hint_font,
                if index == 2 {
                    mix_color(TEXT_MUTED, GOLD_DIM, 100)
                } else {
                    TEXT_MUTED
                },
                false,
            );
        }
        stroke_round_rect(
            hdc,
            rect(1, 1, WHEEL_WIDTH - 2, WHEEL_HEIGHT - 2),
            27,
            WHEEL_GLASS_BORDER,
            1,
        );
        DeleteObject(title_font);
        DeleteObject(tab_font);
        DeleteObject(body_font);
        DeleteObject(focus_font);
        DeleteObject(status_font);
        DeleteObject(detail_font);
        DeleteObject(hint_font);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
    }
    unsafe { frame.finish() };
}

unsafe fn paint(hwnd: HWND) {
    if !OPEN.load(Relaxed) {
        unsafe { paint_hint(hwnd) };
        return;
    }
    unsafe {
        if settings::ui_is_wheel() {
            paint_wheel(hwnd);
        } else {
            paint_compact(hwnd);
        }
    }
}

unsafe fn paint_legacy(hwnd: HWND) {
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
                bottom: 68,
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

        paint_tabs(hdc, body_font, detail_font);
        if panel_tab() != PanelTab::Wardrobe {
            match panel_tab() {
                PanelTab::PlayerOutfits => {
                    paint_player_outfits(hdc, title_font, small_font, detail_font);
                }
                PanelTab::Profiles => {
                    paint_profiles_page(hdc, title_font, body_font, small_font, detail_font);
                }
                PanelTab::Mix => {
                    paint_mix_page(
                        hdc,
                        title_font,
                        body_font,
                        small_font,
                        detail_font,
                        tiny_font,
                    );
                }
                PanelTab::Protagonist => {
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
                }
                PanelTab::Wardrobe | PanelTab::Settings => {}
            }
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
            "MANDYLOVE++ · 整套服装",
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
            &match active_wardrobe_filter() {
                WardrobeFilter::All => {
                    format!("Mandy 自带 9  ·  精选 {}", roster::GUEST_OUTFITS.len())
                }
                WardrobeFilter::Favorites => {
                    format!("收藏 · {} 套", settings::favorite_outfit_slots().len())
                }
                WardrobeFilter::Recent => {
                    format!("最近使用 · {} 套", settings::recent_outfit_slots().len())
                }
            },
            detail_font,
            TEXT_MUTED,
            true,
        );

        let applied_slot = settings::wardrobe_slot();
        let selected_slot = visible_outfit_selection();
        let current = if crate::wears::naked_on() {
            "裸装开启".to_string()
        } else if settings::native_preset() {
            format!("Mandy 自带 {}/9", settings::look(0) + 1)
        } else if settings::wardrobe_preset() {
            format!("使用 {}", shorten(&settings::slot_label(applied_slot), 12))
        } else {
            "自由换装".to_string()
        };
        let current_pill = RECT {
            left: CONTENT_X,
            top: 98,
            right: CONTENT_RIGHT,
            bottom: 128,
        };
        round_rect_colored(hdc, current_pill, 13, SURFACE_ACTIVE, BORDER, 1);
        ellipse_colored(
            hdc,
            RECT {
                left: CONTENT_X + 14,
                top: 108,
                right: CONTENT_X + 24,
                bottom: 118,
            },
            SUCCESS,
        );
        text_in_rect(
            hdc,
            RECT {
                left: CONTENT_X + 34,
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
            &selected_slot.map_or_else(
                || "请选择本页服装".into(),
                |slot| format!("已选 · {}", shorten(&entry_label(slot), 13)),
            ),
            detail_font,
            GOLD_BRIGHT,
            true,
        );

        let pulse = selection_pulse();
        let visible_slots = visible_wardrobe_slots();
        for (visible, slot) in visible_slots.iter().copied().enumerate() {
            let rect = slot_rect(visible);
            let (left, top) = (rect.left, rect.top);
            let selected = Some(slot) == selected_slot;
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
                    "原版服装".to_string(),
                    format!("套装 {}/{}", slot + 1, settings::NATIVE_PRESET_SLOTS),
                )
            } else {
                guest_outfit(slot).map_or_else(
                    || ("未知来源".to_string(), "无效服装".to_string()),
                    |outfit| (outfit.category.to_string(), outfit.label.to_string()),
                )
            };
            let source = if settings::is_favorite_outfit(slot) {
                format!("★ {source}")
            } else {
                source
            };
            let source = shorten(&source, 10);
            let description = if settings::ui_is_english() {
                let translated = localize_english(&description);
                if translated.contains("Details") && is_guest_slot(slot) {
                    format!("Outfit {:03}", slot - settings::NATIVE_PRESET_SLOTS + 1)
                } else {
                    translated
                }
            } else {
                description
            };
            let description = shorten(&description, 15);
            let (state, state_color, state_bg) = if owned {
                ("已就绪", SUCCESS, SUCCESS_BG)
            } else {
                ("待加载", WARNING, WARNING_BG)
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
        if visible_slots.is_empty() {
            let message = match active_wardrobe_filter() {
                WardrobeFilter::Favorites => "还没有收藏服装：选中一套后点击左侧“☆ 收藏当前”",
                WardrobeFilter::Recent => "还没有最近使用记录：应用一套服装后会自动出现在这里",
                WardrobeFilter::All => "",
            };
            if !message.is_empty() {
                text_in_rect(
                    hdc,
                    rect(CONTENT_X, 250, CONTENT_RIGHT - CONTENT_X, 70),
                    message,
                    body_font,
                    TEXT_MUTED,
                    true,
                );
            }
        }

        paint_pagination(hdc, PanelTab::Wardrobe, detail_font);
        for (index, (action, label)) in WARDROBE_BUTTONS.into_iter().enumerate() {
            let primary = action == PanelAction::Apply;
            let enabled = !primary || selected_slot.is_some_and(entry_filled);
            paint_button(
                hdc,
                wardrobe_button_rect(index),
                label,
                small_font,
                action_motion(action),
                enabled,
                primary,
                action == PanelAction::Naked,
            );
        }
        paint_panel_status(hdc, detail_font, "单击选中 · 双击穿戴 · 滚轮翻页");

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
        let tab = PanelTab::Wardrobe;
        let previous = nav_rect(tab, PageDirection::Previous);
        let next = nav_rect(tab, PageDirection::Next);
        assert_eq!(
            page_at(tab, previous.left, previous.top),
            Some(PageDirection::Previous)
        );
        assert_eq!(page_at(tab, next.left, next.top), Some(PageDirection::Next));
        assert_eq!(page_at(tab, 750, PAGE_NAV_Y + 1), None);
        show_page(0);
        assert_eq!(page_at(tab, previous.left, previous.top), None);
        show_page(PAGES - 1);
        assert_eq!(page_at(tab, next.left, next.top), None);
    }

    #[test]
    fn favorites_and_recent_filters_keep_only_valid_cards_in_saved_order() {
        let favorites = [308, 9, PANEL_SLOTS, 2, 9];
        let recent = [7, 308, 7, PANEL_SLOTS + 5];
        assert_eq!(
            displayed_wardrobe_slots_for(WardrobeFilter::Favorites, &favorites, &recent),
            vec![308, 9, 2]
        );
        assert_eq!(
            displayed_wardrobe_slots_for(WardrobeFilter::Recent, &favorites, &recent),
            vec![7, 308]
        );
        assert_eq!(
            displayed_wardrobe_slots_for(WardrobeFilter::All, &favorites, &recent).len(),
            PANEL_SLOTS
        );
    }

    #[test]
    fn wardrobe_filter_controls_stay_inside_the_sidebar_without_overlap() {
        let mut rects = Vec::new();
        for index in 0..3 {
            rects.push(wardrobe_filter_rect(index));
        }
        rects.push(favorite_selected_rect());
        rects.push(language_button_rect());
        for (index, left) in rects.iter().enumerate() {
            assert!(left.left >= 24 && left.right <= 176);
            for right in rects.iter().skip(index + 1) {
                assert!(
                    left.bottom <= right.top || right.bottom <= left.top,
                    "wardrobe filter controls must be stacked without overlap"
                );
            }
        }
        assert_eq!(hit_rect(wardrobe_filter_rect(0), 40, 310), true);
        assert_eq!(wardrobe_filter_at(40, 310), Some(WardrobeFilter::All));
    }

    #[test]
    fn player_outfit_config_buttons_occupy_the_unused_button_slots() {
        let export = wardrobe_button_rect(2);
        let import = wardrobe_button_rect(3);
        let close = wardrobe_button_rect(4);
        assert!(export.right < import.left);
        assert!(import.right < close.left);
        assert!(export.left >= CONTENT_X);
    }

    #[test]
    fn character_profile_page_cards_and_buttons_are_bounded_and_distinct() {
        assert_eq!(crate::profiles::PROFILE_KEYS.len(), 5);
        let mut points = std::collections::HashSet::new();
        for index in 0..crate::profiles::PROFILE_KEYS.len() {
            let bounds = profile_card_rect(index);
            assert!(bounds.left >= CONTENT_X && bounds.right <= CONTENT_RIGHT);
            assert!(points.insert((bounds.left, bounds.top)));
        }
        let mut button_points = std::collections::HashSet::new();
        for index in 0..PROFILE_BUTTON_LABELS.len() {
            let bounds = profile_button_rect(index);
            assert!(bounds.left >= CONTENT_X && bounds.right <= CONTENT_RIGHT);
            assert!(bounds.bottom < 506);
            assert!(button_points.insert((bounds.left, bounds.top)));
        }
        assert_eq!(
            profile_button_rect(0).bottom,
            profile_button_rect(3).top - 12
        );
    }

    #[test]
    fn all_sidebar_tabs_end_before_wardrobe_controls() {
        assert_eq!(PANEL_TABS.len(), 6);
        assert!(sidebar_title_rect().bottom <= tab_rect(PANEL_TABS[0].0).top);
        let last = tab_rect(PANEL_TABS[4].0);
        assert!(last.bottom <= wardrobe_filter_rect(0).top);
        assert!(language_button_rect().top >= favorite_selected_rect().bottom);
    }

    #[test]
    fn english_ui_localizes_controls_and_replaces_unknown_chinese_runs() {
        assert_eq!(localize_english("整套服装"), "Outfits");
        assert_eq!(localize_english("组件混搭"), "Mix & Match");
        assert_eq!(localize_english("连体装"), "One-piece");
        assert_eq!(
            localize_english("单击选中 · 双击穿戴 · 滚轮翻页"),
            "Click to select · Double-click to apply · Scroll to browse"
        );
        for value in [
            "选择部件，再双击服装只替换该部位；其余穿搭与发型妆容保留。",
            "当前替换部件：外套 · 当前服装缺此部件，请选择未标记“缺部件”的服装",
            "套装 12 缺少“袜子”组件，请选择其他服装或部位",
        ] {
            assert!(!localize_english(value).chars().any(|ch| {
                matches!(
                    ch as u32,
                    0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
                )
            }));
        }
        assert_eq!(localize_english("神秘服饰"), "Details");
        assert!(!localize_english("已选 · 未知服饰").chars().any(|ch| {
            matches!(ch as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff)
        }));
    }

    #[test]
    fn compact_panel_uses_game_bindings_for_list_navigation() {
        let bindings = parse_panel_bindings(
            "MoveUp = W\nMoveDown = S\nMoveLeft = A\nMoveRight = D\nA = Shift, Enter\nB = R, Backspace\n",
        );
        assert_eq!(bindings.event_for_key(b'W' as u32), Some(PanelNavEvent::Up));
        assert_eq!(
            bindings.event_for_key(b'S' as u32),
            Some(PanelNavEvent::Down)
        );
        assert_eq!(
            bindings.event_for_key(b'A' as u32),
            Some(PanelNavEvent::Left)
        );
        assert_eq!(
            bindings.event_for_key(b'D' as u32),
            Some(PanelNavEvent::Right)
        );
        assert_eq!(
            bindings.event_for_key(0x10),
            Some(PanelNavEvent::Confirm),
            "the configured gamepad-A keyboard binding must confirm"
        );
        assert_eq!(
            bindings.event_for_key(b'R' as u32),
            Some(PanelNavEvent::Cancel)
        );
        assert_eq!(bindings.event_for_key(b'Z' as u32), None);
    }

    #[test]
    fn language_hotkey_accepts_main_minus_and_numpad_subtract() {
        assert!(is_language_hotkey(VK_OEM_MINUS as u32));
        assert!(is_language_hotkey(VK_SUBTRACT as u32));
        assert!(!is_language_hotkey(VK_OEM_PLUS as u32));
        assert!(!is_language_hotkey(VK_ESCAPE as u32));
    }

    #[test]
    fn gamepad_panel_shortcut_requires_l1_l2_and_a() {
        assert!(gamepad_open_chord_pressed(true, true, true));
        assert!(!gamepad_open_chord_pressed(false, true, true));
        assert!(!gamepad_open_chord_pressed(true, false, true));
        assert!(!gamepad_open_chord_pressed(true, true, false));
    }

    #[test]
    fn detected_gamepads_use_their_native_button_prompts() {
        assert_eq!(
            GamepadFamily::from_name("DualSense Wireless Controller"),
            Some(GamepadFamily::PlayStation)
        );
        assert_eq!(
            GamepadFamily::from_name("Nintendo Switch Pro Controller"),
            Some(GamepadFamily::Nintendo)
        );
        assert_eq!(
            GamepadFamily::from_name("Xbox Wireless Controller"),
            Some(GamepadFamily::Xbox)
        );
        assert_eq!(GamepadFamily::from_sdl_type(3), Some(GamepadFamily::Xbox));
        assert_eq!(
            GamepadFamily::from_sdl_type(5),
            Some(GamepadFamily::PlayStation)
        );
        assert_eq!(
            GamepadFamily::from_sdl_type(8),
            Some(GamepadFamily::Nintendo)
        );
        let xbox = gamepad_prompts_for(GamepadFamily::Xbox);
        assert_eq!(
            (xbox.confirm, xbox.back, xbox.favorite, xbox.open),
            ("A", "B", "X", "LB+LT+A")
        );
        let playstation = gamepad_prompts_for(GamepadFamily::PlayStation);
        assert_eq!(
            (
                playstation.confirm,
                playstation.back,
                playstation.favorite,
                playstation.open
            ),
            ("×", "○", "□", "L1+L2+×")
        );
        let nintendo = gamepad_prompts_for(GamepadFamily::Nintendo);
        assert_eq!(
            (
                nintendo.confirm,
                nintendo.back,
                nintendo.favorite,
                nintendo.open
            ),
            ("B", "A", "Y", "L+ZL+B")
        );
    }

    #[test]
    fn favorite_hotkey_and_gamepad_west_map_to_favorite() {
        assert!(is_favorite_hotkey(b'F' as u32));
        assert!(!is_favorite_hotkey(b'G' as u32));
        let state = PanelGamepadState {
            favorite: true,
            down: true,
            ..PanelGamepadState::default()
        };
        assert_eq!(
            compact_gamepad_action_from_state(state),
            CompactGamepadAction::Favorite
        );
    }

    #[test]
    fn gamepad_navigation_keeps_confirm_and_cancel_priority() {
        let confirm = PanelGamepadState {
            confirm: true,
            down: true,
            ..PanelGamepadState::default()
        };
        assert_eq!(
            compact_gamepad_action_from_state(confirm),
            CompactGamepadAction::Confirm
        );
        let cancel = PanelGamepadState {
            cancel: true,
            left: true,
            ..PanelGamepadState::default()
        };
        assert_eq!(
            compact_gamepad_action_from_state(cancel),
            CompactGamepadAction::Cancel
        );
    }

    #[test]
    fn compact_transitions_finish_and_settle_at_full_visibility() {
        let duration = Duration::from_millis(190);
        assert_eq!(transition_progress(None, duration), u8::MAX);
        assert!(
            transition_progress(Some(Instant::now()), duration) < u8::MAX,
            "a fresh transition must animate instead of snapping"
        );
        assert_eq!(
            transition_progress(
                Some(
                    Instant::now()
                        .checked_sub(Duration::from_secs(1))
                        .expect("clock supports a one-second rewind")
                ),
                duration
            ),
            u8::MAX
        );
    }

    #[test]
    fn custom_slot_controls_describe_each_operation() {
        assert_eq!(
            PHOTO_BUTTONS,
            ["扫描附近", "下一个候选", "确认保存", "应用槽位", "删除槽位"]
        );
    }

    #[test]
    fn photo_confirmation_is_scoped_to_one_slot_and_requires_a_second_click() {
        let state = Mutex::new(None);
        assert!(!arm_photo_action(&state, 2));
        assert!(photo_action_armed(&state, 2));
        assert!(!photo_action_armed(&state, 3));
        assert!(arm_photo_action(&state, 2));
        assert!(!photo_action_armed(&state, 2));
    }

    #[test]
    fn expired_photo_confirmation_cannot_authorize_a_change() {
        let expired = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .expect("clock supports a one-second rewind");
        let state = Mutex::new(Some((4, expired)));
        assert!(!photo_action_armed(&state, 4));
        assert!(!arm_photo_action(&state, 4));
        assert!(photo_action_armed(&state, 4));
    }

    #[test]
    fn linked_cards_open_their_matching_action_page() {
        let old_tab = PANEL_TAB.load(Relaxed);
        PANEL_TAB.store(PanelTab::Mix as u8, Relaxed);
        assert_eq!(
            linked_actions_section(PanelTarget::Outfit(1)),
            Some(CompactSection::MixActions)
        );
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        assert_eq!(
            linked_actions_section(PanelTarget::Model(PanelAction::SelectMandy)),
            Some(CompactSection::ModelsManage)
        );
        PANEL_TAB.store(PanelTab::PlayerOutfits as u8, Relaxed);
        assert_eq!(
            linked_actions_section(PanelTarget::PlayerOutfit(0)),
            Some(CompactSection::OutfitsActions)
        );
        PANEL_TAB.store(PanelTab::Profiles as u8, Relaxed);
        assert_eq!(
            linked_actions_section(PanelTarget::Profile(0)),
            Some(CompactSection::ProfilesActions)
        );
        PANEL_TAB.store(old_tab, Relaxed);
    }

    #[test]
    fn choosing_mix_part_advances_to_a_matching_outfit() {
        let old_tab = PANEL_TAB.load(Relaxed);
        let old_section = compact_section();
        let old_part = SELECTED_PART.load(Relaxed);
        let old_page = PAGE.load(Relaxed);
        let old_focus = COMPACT_FOCUS.load(Relaxed);
        PANEL_TAB.store(PanelTab::Mix as u8, Relaxed);
        set_compact_section(CompactSection::MixParts);
        clicked(PanelTarget::Part(ClothingPart::Bottom), false);
        assert_eq!(compact_section(), CompactSection::MixCatalog);
        assert_eq!(selected_part(), ClothingPart::Bottom);
        let items = compact_items();
        let focused = compact_focus_index(&items);
        let PanelTarget::Outfit(slot) = items[focused].target else {
            panic!("a mix catalogue must focus an outfit");
        };
        assert!(crate::wears::guest_outfit_has_part(
            slot,
            ClothingPart::Bottom
        ));
        PANEL_TAB.store(old_tab, Relaxed);
        COMPACT_SECTION.store(old_section as u8, Relaxed);
        SELECTED_PART.store(old_part as u8, Relaxed);
        PAGE.store(old_page, Relaxed);
        COMPACT_FOCUS.store(old_focus, Relaxed);
    }

    #[test]
    fn second_single_click_opens_the_linked_outfit_actions() {
        let old_tab = PANEL_TAB.load(Relaxed);
        let old_section = compact_section();
        let old_slot = SELECTED_SLOT.load(Relaxed);
        let old_page = PAGE.load(Relaxed);
        let old_focus = COMPACT_FOCUS.load(Relaxed);
        set_panel_tab(PanelTab::Wardrobe);
        set_compact_section(CompactSection::WardrobeCatalog);
        let slots = visible_wardrobe_slots();
        let target = slots[0];
        let other = slots
            .iter()
            .copied()
            .find(|&slot| slot != target)
            .expect("catalogue needs at least two outfits");
        SELECTED_SLOT.store(other as isize, Relaxed);
        clicked(PanelTarget::Outfit(target), false);
        assert_eq!(compact_section(), CompactSection::WardrobeCatalog);
        clicked(PanelTarget::Outfit(target), false);
        assert_eq!(compact_section(), CompactSection::WardrobeActions);
        PANEL_TAB.store(old_tab, Relaxed);
        COMPACT_SECTION.store(old_section as u8, Relaxed);
        SELECTED_SLOT.store(old_slot, Relaxed);
        PAGE.store(old_page, Relaxed);
        COMPACT_FOCUS.store(old_focus, Relaxed);
    }

    #[test]
    fn wheel_sectors_start_at_top_and_advance_clockwise() {
        let layout = wheel_layout_for(WHEEL_WIDTH, WHEEL_HEIGHT);
        let radius = (layout.ring_inner_radius + layout.ring_outer_radius) as f32 / 2.0;
        let top = wheel_polar_point(layout, radius, -90.0);
        assert_eq!(
            wheel_sector_index_at(layout, top.x, top.y, WHEEL_TABS.len(), 0.0),
            Some(0)
        );
        let lower_right = wheel_polar_point(layout, radius, 54.0);
        assert_eq!(
            wheel_sector_index_at(layout, lower_right.x, lower_right.y, WHEEL_TABS.len(), 0.0),
            Some(2)
        );
        let left = wheel_polar_point(layout, radius, 180.0);
        assert_eq!(
            wheel_sector_index_at(layout, left.x, left.y, WHEEL_TABS.len(), 0.0),
            Some(4)
        );
    }

    #[test]
    fn wheel_uses_one_large_responsive_ring_with_wide_sector_gaps() {
        assert_eq!(WHEEL_TABS.len(), 5);
        let layout = wheel_layout_for(1920, 1080);
        assert_eq!((layout.width, layout.height), (1920, 1080));
        assert!(layout.ring_outer_radius > 450);
        assert_eq!(layout.ring_inner_radius - layout.hub_radius, WHEEL_HUB_GAP);
        assert_eq!(WHEEL_VISIBLE_ITEMS, 8);
        assert!(WHEEL_GAP_DEGREES >= 10.0);
        let radius = (layout.ring_inner_radius + layout.ring_outer_radius) as f32 / 2.0;
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_section = COMPACT_SECTION.load(Relaxed);
        let original_focus = COMPACT_FOCUS.load(Relaxed);
        let original_root = WHEEL_ROOT.load(Relaxed);
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        COMPACT_FOCUS.store(0, Relaxed);
        WHEEL_ROOT.store(true, Relaxed);
        let top = wheel_polar_point(layout, radius, -90.0);
        assert_eq!(
            wheel_target_at_with_layout(layout, top.x, top.y),
            Some(PanelTarget::Tab(PanelTab::Wardrobe))
        );
        let gap_angle = -90.0 + 360.0 / WHEEL_TABS.len() as f32 / 2.0;
        let gap = wheel_polar_point(layout, radius, gap_angle);
        assert_eq!(
            wheel_target_at_with_layout(layout, gap.x, gap.y),
            None,
            "the enlarged gap between sectors must not accept accidental clicks"
        );
        WHEEL_ROOT.store(false, Relaxed);
        COMPACT_SECTION.store(CompactSection::ModelsRoot as u8, Relaxed);
        let subwheel = compact_items();
        let subwheel_target = wheel_target_at_with_layout(layout, top.x, top.y);
        assert_eq!(
            subwheel_target,
            subwheel.first().map(|item| item.target),
            "a feature wheel replaces the root wheel instead of opening a side list"
        );
        let subwheel_visible = wheel_visible_count(0, subwheel.len());
        let second_point =
            wheel_polar_point(layout, radius, -90.0 + 360.0 / subwheel_visible as f32);
        assert_eq!(
            wheel_index_at_with_items(layout, &subwheel, second_point.x, second_point.y),
            Some(1)
        );
        assert!(apply_wheel_hover_index(Some(1)));
        assert!(!apply_wheel_hover_index(Some(1)));
        assert_eq!(COMPACT_FOCUS.load(Relaxed), 1);
        assert_eq!(
            wheel_target_at_with_layout(layout, second_point.x, second_point.y),
            subwheel.get(1).map(|item| item.target),
            "hovering a sector must change focus without rotating it under the pointer"
        );
        assert_eq!(
            wheel_target_at_with_layout(layout, layout.center_x, layout.center_y),
            Some(PanelTarget::WheelRoot)
        );
        let hint = wheel_hint_panel_rect(layout);
        let hint_center = POINT {
            x: (hint.left + hint.right) / 2,
            y: (hint.top + hint.bottom) / 2,
        };
        let hint_distance = (((hint_center.x - layout.center_x).pow(2)
            + (hint_center.y - layout.center_y).pow(2)) as f32)
            .sqrt();
        assert!(hint_distance > layout.ring_outer_radius as f32);
        assert_eq!(
            wheel_target_at_with_layout(layout, hint_center.x, hint_center.y),
            None
        );
        PANEL_TAB.store(original_tab, Relaxed);
        COMPACT_SECTION.store(original_section, Relaxed);
        COMPACT_FOCUS.store(original_focus, Relaxed);
        WHEEL_ROOT.store(original_root, Relaxed);
    }

    #[test]
    fn wheel_switches_fixed_groups_only_at_group_boundaries() {
        assert_eq!(wheel_window_start(0, 300), 0);
        assert_eq!(wheel_window_start(7, 300), 0);
        assert_eq!(wheel_window_start(8, 300), 8);
        assert_eq!(wheel_window_start(299, 300), 296);
        assert_eq!(wheel_visible_count(296, 300), 4);
        assert_eq!(wheel_window_start(0, 5), 0);
        assert_eq!(wheel_visible_count(0, 5), 5);
    }

    #[test]
    fn wheel_window_uses_a_transparent_color_key_outside_its_shapes() {
        let (wheel_key, wheel_flags) = panel_layered_mode(true);
        assert_eq!(wheel_key, WHEEL_KEY_COLOR);
        assert_ne!(wheel_flags & LWA_COLORKEY, 0);
        assert_ne!(wheel_flags & LWA_ALPHA, 0);
        let (list_key, list_flags) = panel_layered_mode(false);
        assert_eq!(list_key, 0);
        assert_eq!(list_flags, LWA_ALPHA);
    }

    #[test]
    fn wheel_scrolls_full_outfit_set_without_previous_or_next_buttons() {
        let original_filter = WARDROBE_FILTER.load(Relaxed);
        let original_page = PAGE.load(Relaxed);
        WARDROBE_FILTER.store(WardrobeFilter::All as u8, Relaxed);
        PAGE.store(0, Relaxed);
        let wheel_slots = browsable_wardrobe_slots_for(true);
        let list_slots = browsable_wardrobe_slots_for(false);
        assert!(wheel_slots.len() > PAGE_SLOTS);
        assert_eq!(list_slots.len(), PAGE_SLOTS);
        let raw = vec![
            CompactItem::new(PanelTarget::Outfit(20), "A", ""),
            CompactItem::new(
                PanelTarget::Page(PanelTab::Wardrobe, PageDirection::Previous),
                "上一页",
                "",
            ),
            CompactItem::new(PanelTarget::Outfit(21), "B", ""),
            CompactItem::new(
                PanelTarget::Page(PanelTab::Wardrobe, PageDirection::Next),
                "下一页",
                "",
            ),
        ];
        let filtered = wheel_scroll_items(raw);
        assert_eq!(filtered.len(), 2);
        assert!(filtered
            .iter()
            .all(|item| matches!(item.target, PanelTarget::Outfit(_))));
        WARDROBE_FILTER.store(original_filter, Relaxed);
        PAGE.store(original_page, Relaxed);
    }

    #[test]
    fn compact_layout_is_small_top_right_and_keeps_focus_visible() {
        assert!(COMPACT_WIDTH < WIDTH);
        assert!(COMPACT_HEIGHT > HEIGHT);
        for (tab, _) in PANEL_TABS {
            let bounds = compact_tab_rect(tab);
            assert!(bounds.left >= 0 && bounds.right <= COMPACT_WIDTH);
            assert!(
                compact_tab_label(tab).chars().count() <= 8,
                "tab labels must stay compact enough for the icon and text"
            );
        }
        let list_panel = compact_list_panel_rect();
        let first = compact_row_rect(0);
        let last = compact_row_rect(COMPACT_VISIBLE_ROWS - 1);
        assert!(first.left > list_panel.left && first.right < list_panel.right);
        assert!(first.top > list_panel.top && last.bottom < list_panel.bottom);
        assert!(last.bottom < COMPACT_FOOTER_Y);
        let footer_panel = compact_footer_panel_rect();
        assert!(list_panel.bottom < footer_panel.top);
        assert!(footer_panel.bottom < COMPACT_HEIGHT - 2);
        assert!(footer_panel.left > 3 && footer_panel.right < COMPACT_WIDTH - 3);
        for focus in 0..64 {
            let start = compact_window_start(focus, 64);
            assert!(focus >= start);
            assert!(focus < start + COMPACT_VISIBLE_ROWS);
        }
    }

    #[test]
    fn every_compact_tab_builds_a_keyboard_navigable_list() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_page = PAGE.load(Relaxed);
        let original_slot = SELECTED_SLOT.load(Relaxed);
        let original_protagonist = SELECTED_PROTAGONIST.load(Relaxed);
        let original_profile = SELECTED_PROFILE.load(Relaxed);
        let original_focus = COMPACT_FOCUS.load(Relaxed);
        for (tab, _) in PANEL_TABS {
            PANEL_TAB.store(tab as u8, Relaxed);
            PAGE.store(0, Relaxed);
            let items = compact_items();
            assert!(
                !items.is_empty(),
                "{} must not render an empty list",
                tab as u8
            );
            assert!(items.iter().any(|item| item.enabled));
            assert!(items.iter().all(|item| !item.title.is_empty()));
            let enabled_index = items.iter().position(|item| item.enabled).unwrap();
            COMPACT_FOCUS.store(enabled_index as isize, Relaxed);
            let window_start = compact_window_start(enabled_index, items.len());
            if enabled_index >= window_start && enabled_index < window_start + COMPACT_VISIBLE_ROWS
            {
                let row = compact_row_rect(enabled_index - window_start);
                assert_eq!(
                    compact_target_at(row.left + 4, row.top + 4),
                    Some(items[enabled_index].target)
                );
            }
        }
        PANEL_TAB.store(original_tab, Relaxed);
        PAGE.store(original_page, Relaxed);
        SELECTED_SLOT.store(original_slot, Relaxed);
        SELECTED_PROTAGONIST.store(original_protagonist, Relaxed);
        SELECTED_PROFILE.store(original_profile, Relaxed);
        COMPACT_FOCUS.store(original_focus, Relaxed);
    }

    #[test]
    fn custom_model_submenus_expose_all_thirty_saved_slots() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_section = COMPACT_SECTION.load(Relaxed);
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        let mut seen = Vec::new();
        for (section, start) in [
            (CompactSection::ModelsCustom01, 0usize),
            (CompactSection::ModelsCustom11, 10),
            (CompactSection::ModelsCustom21, 20),
        ] {
            COMPACT_SECTION.store(section as u8, Relaxed);
            let items = compact_items();
            assert_eq!(
                items.first().map(|item| item.target),
                Some(PanelTarget::Back)
            );
            let slots: Vec<_> = items
                .into_iter()
                .filter_map(|item| match item.target {
                    PanelTarget::Model(PanelAction::SelectPhoto(slot)) => Some(slot),
                    _ => None,
                })
                .collect();
            assert_eq!(slots, (start..start + 10).collect::<Vec<_>>());
            seen.extend(slots);
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..photos::SLOTS.len()).collect::<Vec<_>>());
        PANEL_TAB.store(original_tab, Relaxed);
        COMPACT_SECTION.store(original_section, Relaxed);
    }

    #[test]
    fn custom_slot_rows_expose_saved_or_empty_status_dots() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_section = COMPACT_SECTION.load(Relaxed);
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        COMPACT_SECTION.store(CompactSection::ModelsCustom01 as u8, Relaxed);
        let custom: Vec<_> = compact_items()
            .into_iter()
            .filter_map(|item| match item.target {
                PanelTarget::Model(PanelAction::SelectPhoto(slot)) => Some((slot, item.status_dot)),
                _ => None,
            })
            .collect();
        assert_eq!(custom.len(), 10);
        for (slot, dot) in custom {
            assert_eq!(dot, Some(photos::get(slot).is_some()));
        }
        PANEL_TAB.store(original_tab, Relaxed);
        COMPACT_SECTION.store(original_section, Relaxed);
    }

    #[test]
    fn save_target_page_lists_all_thirty_slots_with_status_dots() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_section = COMPACT_SECTION.load(Relaxed);
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        COMPACT_SECTION.store(CompactSection::ModelsSaveTarget as u8, Relaxed);
        let items = compact_items();
        assert_eq!(
            items.first().map(|item| item.target),
            Some(PanelTarget::Back)
        );
        let targets: Vec<_> = items
            .into_iter()
            .filter_map(|item| match item.target {
                PanelTarget::PhotoSaveTarget(slot) => Some((slot, item.status_dot)),
                _ => None,
            })
            .collect();
        assert_eq!(targets.len(), photos::SLOTS.len());
        for (slot, (target, dot)) in targets.into_iter().enumerate() {
            assert_eq!(target, slot);
            assert_eq!(dot, Some(photos::get(slot).is_some()));
        }
        PANEL_TAB.store(original_tab, Relaxed);
        COMPACT_SECTION.store(original_section, Relaxed);
    }

    #[test]
    fn save_target_falls_back_to_scan_slot_when_unset_or_invalid() {
        let original = PHOTO_SAVE_TARGET.swap(usize::MAX, Relaxed);
        assert_eq!(photo_save_target(7), 7);
        PHOTO_SAVE_TARGET.store(4, Relaxed);
        assert_eq!(photo_save_target(7), 4);
        PHOTO_SAVE_TARGET.store(photos::SLOTS.len(), Relaxed);
        assert_eq!(photo_save_target(7), 7);
        PHOTO_SAVE_TARGET.store(original, Relaxed);
    }

    #[test]
    fn empty_custom_slot_opens_management_and_queues_automatic_scan() {
        let Some(empty) = (0..photos::SLOTS.len()).find(|&slot| photos::get(slot).is_none()) else {
            return;
        };
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_section = COMPACT_SECTION.load(Relaxed);
        let original_selected = SELECTED_PROTAGONIST.load(Relaxed);
        let original_target = PHOTO_SAVE_TARGET.load(Relaxed);
        let original_focus = photos::current();
        let original_action = ACTION.lock().unwrap_or_else(|e| e.into_inner()).take();
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        COMPACT_SECTION.store(CompactSection::ModelsCustom01 as u8, Relaxed);
        SELECTED_PROTAGONIST.store(PanelAction::SelectPhoto(empty).code(), Relaxed);
        clicked(PanelTarget::Model(PanelAction::SelectPhoto(empty)), false);
        assert_eq!(compact_section(), CompactSection::ModelsManage);
        assert_eq!(photo_save_target(empty), empty);
        assert!(matches!(
            take_action(),
            Some((PanelAction::SearchPhoto(slot), _)) if slot == empty
        ));
        PANEL_TAB.store(original_tab, Relaxed);
        COMPACT_SECTION.store(original_section, Relaxed);
        SELECTED_PROTAGONIST.store(original_selected, Relaxed);
        PHOTO_SAVE_TARGET.store(original_target, Relaxed);
        match original_focus {
            Some(slot) => photos::focus(slot),
            None => photos::reset(),
        }
        *ACTION.lock().unwrap_or_else(|e| e.into_inner()) = original_action;
    }

    #[test]
    fn choosing_save_target_keeps_the_scanned_candidate_source() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_section = COMPACT_SECTION.load(Relaxed);
        let original_selected = SELECTED_PROTAGONIST.load(Relaxed);
        let original_target = PHOTO_SAVE_TARGET.load(Relaxed);
        let original_focus = photos::current();
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        COMPACT_SECTION.store(CompactSection::ModelsSaveTarget as u8, Relaxed);
        SELECTED_PROTAGONIST.store(PanelAction::SelectPhoto(2).code(), Relaxed);
        photos::focus(2);
        clicked(PanelTarget::PhotoSaveTarget(9), false);
        assert_eq!(compact_section(), CompactSection::ModelsManage);
        assert_eq!(photos::current(), Some(2));
        assert_eq!(photo_save_target(2), 9);
        PANEL_TAB.store(original_tab, Relaxed);
        COMPACT_SECTION.store(original_section, Relaxed);
        SELECTED_PROTAGONIST.store(original_selected, Relaxed);
        PHOTO_SAVE_TARGET.store(original_target, Relaxed);
        match original_focus {
            Some(slot) => photos::focus(slot),
            None => photos::reset(),
        }
    }

    #[test]
    fn model_root_menu_separates_builtin_custom_and_management_pages() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_section = COMPACT_SECTION.load(Relaxed);
        PANEL_TAB.store(PanelTab::Protagonist as u8, Relaxed);
        COMPACT_SECTION.store(CompactSection::ModelsRoot as u8, Relaxed);
        let targets: Vec<_> = compact_items()
            .into_iter()
            .map(|item| item.target)
            .collect();
        assert_eq!(
            targets,
            vec![
                PanelTarget::Submenu(CompactSection::ModelsBuiltin),
                PanelTarget::Submenu(CompactSection::ModelsCustom01),
                PanelTarget::Submenu(CompactSection::ModelsCustom11),
                PanelTarget::Submenu(CompactSection::ModelsCustom21),
                PanelTarget::Submenu(CompactSection::ModelsManage),
                PanelTarget::Submenu(CompactSection::ModelsMaintenance),
            ]
        );
        PANEL_TAB.store(original_tab, Relaxed);
        COMPACT_SECTION.store(original_section, Relaxed);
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
        assert_eq!(preferred_open_slot(-1, settings::USER_PRESET_START + 4), 0);
    }

    #[test]
    fn every_visible_action_has_a_distinct_hit_rectangle() {
        for (index, (expected, _)) in WARDROBE_BUTTONS.into_iter().enumerate() {
            let r = wardrobe_button_rect(index);
            assert_eq!(action_at(r.left, r.top), Some(expected));
            assert_eq!(action_at(r.right, r.top), None);
            assert_eq!(action_at(r.left, r.bottom), None);
        }
        let restore = restore_original_rect();
        let diagnostics = diagnostics_rect();
        let apply = model_apply_rect();
        let close = model_close_rect();
        assert!(hit_rect(restore, restore.left, restore.top));
        assert!(hit_rect(diagnostics, diagnostics.left, diagnostics.top));
        assert!(restore.right <= diagnostics.left);
        assert!(diagnostics.right <= apply.left);
        assert!(apply.right <= close.left);
        assert_eq!(
            PanelAction::from_code(PanelAction::RestoreOriginal.code()),
            Some(PanelAction::RestoreOriginal)
        );
        assert_eq!(
            PanelAction::from_code(PanelAction::ExportDiagnostics.code()),
            Some(PanelAction::ExportDiagnostics)
        );
    }

    #[test]
    fn explicit_model_apply_has_its_own_button_and_accepts_only_ready_models() {
        assert!(model_apply_at(MODEL_APPLY_LEFT, MODEL_ACTION_Y));
        assert!(!model_apply_at(MODEL_APPLY_RIGHT, MODEL_ACTION_Y));
        assert!(!model_apply_at(MODEL_APPLY_LEFT, MODEL_ACTION_Y + ACTION_H));
        assert_eq!(
            protagonist_control_at_page(MODEL_APPLY_LEFT, MODEL_ACTION_Y, 0),
            None
        );
        assert_eq!(
            applicable_model(Some(PanelAction::SelectVicki), |_| false),
            Some((PanelAction::SelectVicki, "Vicki"))
        );
        assert_eq!(applicable_model(None, |_| true), None);
        assert_eq!(applicable_model(Some(PanelAction::Close), |_| true), None);
        assert_eq!(
            applicable_model(Some(PanelAction::SelectPhoto(2)), |_| false),
            None
        );
        assert_eq!(
            applicable_model(Some(PanelAction::SelectPhoto(2)), |i| i == 2),
            Some((PanelAction::SelectPhoto(2), photos::SLOTS[2].1))
        );
    }

    #[test]
    fn a_custom_model_does_not_mark_the_builtin_fallback_as_current() {
        for current in 0..photos::SLOTS.len() {
            let active = PROTAGONIST_CARDS
                .iter()
                .filter(|&&(action, id, ..)| {
                    model_card_is_current(action, id, "mandy", Some(current))
                })
                .count();
            assert_eq!(active, 1);
        }
    }

    #[test]
    fn navigational_tabs_match_their_drawn_bounds() {
        for (tab, _) in PANEL_TABS {
            let r = tab_rect(tab);
            assert_eq!(tab_at(r.left, r.top), Some(tab));
            assert_eq!(tab_at(r.right, r.top), None);
            assert_eq!(tab_at(r.left, r.bottom), None);
        }
    }

    #[test]
    fn all_protagonist_cards_have_non_overlapping_paged_hit_rectangles() {
        assert_eq!(PROTAGONIST_CARDS.len(), 4 + photos::SLOTS.len());
        assert_eq!(PROTAGONIST_PAGES, 4);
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
            protagonist_control_at_page(model_close_rect().left, MODEL_ACTION_Y, 0),
            Some(PanelAction::Close)
        );
        let nav = nav_rect(PanelTab::Protagonist, PageDirection::Next);
        assert_eq!(protagonist_control_at_page(nav.left, nav.top, 0), None);
        let (left, top, ..) = protagonist_card_rect(4);
        assert_eq!(
            protagonist_control_at_page(left, top, 0),
            Some(PanelAction::SelectPhoto(0))
        );
        let (left, top, ..) = protagonist_card_rect(3);
        assert_eq!(
            protagonist_control_at_page(left, top, 3),
            Some(PanelAction::SelectPhoto(29))
        );
        let mut codes = std::collections::HashSet::new();
        for i in 0..photos::SLOTS.len() {
            for action in [
                PanelAction::SelectPhoto(i),
                PanelAction::SearchPhoto(i),
                PanelAction::ConfirmPhoto(i),
                PanelAction::DeletePhoto(i),
            ] {
                assert!(codes.insert(action.code()));
                assert_eq!(PanelAction::from_code(action.code()), Some(action));
            }
        }
        for n in 0..PHOTO_BUTTONS.len() {
            let r = photo_button_rect(n);
            assert_eq!(photo_button(r.left, r.top), Some(n));
        }
    }

    #[test]
    fn selected_part_is_isolated_to_the_mix_page() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_part = SELECTED_PART.load(Relaxed);
        PANEL_TAB.store(PanelTab::Wardrobe as u8, Relaxed);
        SELECTED_PART.store(ClothingPart::Outer as u8, Relaxed);
        assert_eq!(selected_part(), ClothingPart::Whole);
        PANEL_TAB.store(PanelTab::Mix as u8, Relaxed);
        assert_eq!(selected_part(), ClothingPart::Outer);
        PANEL_TAB.store(original_tab, Relaxed);
        SELECTED_PART.store(original_part, Relaxed);
    }

    #[test]
    fn mix_page_lists_only_curated_guest_outfits_and_keeps_paging_clickable() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_page = PAGE.load(Relaxed);
        let original_selected = SELECTED_SLOT.load(Relaxed);
        PANEL_TAB.store(PanelTab::Mix as u8, Relaxed);
        PAGE.store(0, Relaxed);
        assert_eq!(
            displayed_panel_slots(),
            (settings::NATIVE_PRESET_SLOTS..PANEL_SLOTS).collect::<Vec<_>>()
        );
        assert!(visible_wardrobe_slots()
            .iter()
            .all(|&slot| is_guest_slot(slot)));
        let next = nav_rect(PanelTab::Mix, PageDirection::Next);
        assert_eq!(
            page_at(PanelTab::Mix, next.left, next.top),
            Some(PageDirection::Next)
        );
        let first = visible_wardrobe_slots()[0];
        let bounds = slot_rect(0);
        assert_eq!(
            panel_target_at(bounds.left, bounds.top),
            Some(PanelTarget::Outfit(first))
        );
        PANEL_TAB.store(original_tab, Relaxed);
        PAGE.store(original_page, Relaxed);
        SELECTED_SLOT.store(original_selected, Relaxed);
    }

    #[test]
    fn mix_part_buttons_are_bounded_distinct_and_hit_testable() {
        let original_tab = PANEL_TAB.load(Relaxed);
        PANEL_TAB.store(PanelTab::Mix as u8, Relaxed);
        let mut rects = Vec::new();
        for (index, part) in MIX_PARTS.into_iter().enumerate() {
            let bounds = mix_part_rect(index);
            assert!(bounds.left >= CONTENT_X && bounds.right <= CONTENT_RIGHT);
            assert!(bounds.bottom < SLOT_Y);
            assert_eq!(
                panel_target_at(bounds.left, bounds.top),
                Some(PanelTarget::Part(part))
            );
            for other in &rects {
                assert!(
                    bounds.right <= *other || *other <= bounds.left,
                    "mix part controls must not overlap"
                );
            }
            rects.push(bounds.left);
        }
        assert_eq!(mix_part_at(CONTENT_X, MIX_PART_Y + MIX_PART_H), None);
        PANEL_TAB.store(original_tab, Relaxed);
    }

    #[test]
    fn mix_application_rejects_outfits_missing_the_selected_part() {
        let original_tab = PANEL_TAB.load(Relaxed);
        let original_part = SELECTED_PART.load(Relaxed);
        PANEL_TAB.store(PanelTab::Mix as u8, Relaxed);
        SELECTED_PART.store(ClothingPart::Socks as u8, Relaxed);
        let with_socks = (settings::NATIVE_PRESET_SLOTS..PANEL_SLOTS)
            .find(|&slot| crate::wears::guest_outfit_has_part(slot, ClothingPart::Socks));
        let without_socks = (settings::NATIVE_PRESET_SLOTS..PANEL_SLOTS)
            .find(|&slot| !crate::wears::guest_outfit_has_part(slot, ClothingPart::Socks));
        assert_eq!(
            with_socks.is_some_and(outfit_can_apply),
            with_socks.is_some()
        );
        assert!(without_socks.is_some());
        assert!(!outfit_can_apply(without_socks.unwrap()));
        PANEL_TAB.store(original_tab, Relaxed);
        SELECTED_PART.store(original_part, Relaxed);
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
            page_motion(PanelTab::Wardrobe, PageDirection::Next),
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
            target: PanelTarget::Outfit(42),
        };
        let second = PanelClick {
            down_at: first_down + Duration::from_millis(220),
            x: 123,
            y: 182,
            target: PanelTarget::Outfit(42),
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
                target: PanelTarget::Outfit(43),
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

    fn click_at(target: PanelTarget, down_at: Instant) -> PanelClick {
        PanelClick {
            down_at,
            target,
            x: 120,
            y: 180,
        }
    }

    fn release(
        sequence: &mut ClickSequence,
        at: Option<PanelClick>,
    ) -> Option<(PanelTarget, bool)> {
        sequence.up(at, Duration::from_millis(500), (8, 8), (4, 4))
    }

    #[test]
    fn rapid_card_navigation_and_drag_never_apply_an_outfit() {
        let at = Instant::now();
        let first = PanelTarget::Outfit(7);
        let next = PanelTarget::Page(PanelTab::Wardrobe, PageDirection::Next);
        let card = click_at(first, at);
        let page = click_at(next, at + Duration::from_millis(100));
        let mut sequence = ClickSequence::new();
        sequence.down(Some(card));
        assert_eq!(release(&mut sequence, Some(card)), Some((first, false)));
        sequence.down(Some(page));
        assert_eq!(release(&mut sequence, Some(page)), Some((next, false)));
        sequence.down(Some(card));
        sequence.cancel_drag(None, (4, 4));
        assert_eq!(release(&mut sequence, Some(card)), None);
        sequence.down(Some(card));
        assert_eq!(release(&mut sequence, Some(page)), None);
        sequence.down(Some(card));
        assert_eq!(release(&mut sequence, Some(card)), Some((first, false)));
        let other = click_at(PanelTarget::Outfit(8), page.down_at);
        sequence.down(Some(other));
        assert_eq!(
            release(&mut sequence, Some(other)),
            Some((other.target, false))
        );
    }

    #[test]
    fn exact_card_pair_applies_on_second_release_but_interrupted_pair_does_not() {
        let at = Instant::now();
        for target in [
            PanelTarget::Outfit(9),
            PanelTarget::PlayerOutfit(9),
            PanelTarget::Model(PanelAction::SelectPhoto(29)),
        ] {
            let card = click_at(target, at);
            let second = click_at(target, at + Duration::from_millis(110));
            let mut sequence = ClickSequence::new();
            sequence.down(Some(card));
            assert_eq!(release(&mut sequence, Some(card)), Some((target, false)));
            sequence.down(Some(second));
            assert_eq!(release(&mut sequence, Some(second)), Some((target, true)));
            sequence.down(Some(card));
            assert_eq!(release(&mut sequence, Some(card)), Some((target, false)));
            sequence = ClickSequence::new(); // scroll, close/reopen, or focus loss
            sequence.down(Some(second));
            assert_eq!(release(&mut sequence, Some(second)), Some((target, false)));
        }
    }

    #[test]
    fn explicit_buttons_run_once_and_drag_or_disabled_release_runs_nothing() {
        let at = Instant::now();
        let save = PanelTarget::WardrobeAction(
            PanelAction::SavePlayerOutfit,
            Some(settings::USER_PRESET_START),
        );
        let first = click_at(save, at);
        let second = click_at(save, at + Duration::from_millis(100));
        let mut sequence = ClickSequence::new();
        sequence.down(Some(first));
        assert_eq!(release(&mut sequence, Some(first)), Some((save, false)));
        sequence.down(Some(second));
        assert_eq!(release(&mut sequence, Some(second)), None);
        sequence.down(Some(first));
        assert_eq!(release(&mut sequence, None), None);
        sequence.down(Some(first));
        assert_eq!(
            release(
                &mut sequence,
                Some(PanelClick {
                    x: first.x + 8,
                    ..first
                })
            ),
            None
        );
    }

    #[test]
    fn wheel_accumulates_small_steps_and_clamps_both_page_limits() {
        assert_eq!(wheel_steps(0, -40), (0, -40));
        assert_eq!(wheel_steps(-40, -80), (1, 0));
        assert_eq!(wheel_steps(10, 250), (-2, 20));
        assert_eq!(apply_page_delta(0, PROTAGONIST_PAGES, -1), 0);
        assert_eq!(apply_page_delta(3, PROTAGONIST_PAGES, 3), 3);
        assert_eq!(apply_page_delta(2, PROTAGONIST_PAGES, -1), 1);
    }

    #[test]
    fn action_records_the_exact_slot_even_if_selection_changes() {
        let original = selected_slot();
        let actual = settings::USER_PRESET_START + 3;
        assert!(request_action(PanelAction::SavePlayerOutfit, Some(actual)));
        SELECTED_SLOT.store((original + 1) as isize, Relaxed);
        assert!(!request_action(PanelAction::Apply, Some(0)));
        assert_eq!(take_action(), Some((PanelAction::SavePlayerOutfit, actual)));
        SELECTED_SLOT.store(original as isize, Relaxed);
    }
}
