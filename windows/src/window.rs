//! The window, the icon in the notification area and its menu. They show what `View` says and
//! pass on what the user asks for. Windows' own controls do the work, so that the keyboard and
//! screen readers work as anywhere else.

mod lists;
mod names;

use ad150_windows::{
    blocker::{self, Order, Places},
    keeper::{self, KEEP, KEPT, STAY_OFF},
    registry::{BROWSERS as KNOWN, IN_BACKGROUND, installed, is_dark},
    setup::{self, END, QUIT, REMOVE as TAKE_BACK, SILENT, class},
    view::{Counts, State, Update, View, grouped},
    wide,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    mem::size_of,
    path::Path,
    ptr::{null, null_mut},
    rc::Rc,
    sync::{Arc, Mutex, mpsc::Sender},
    thread::JoinHandle,
    time::SystemTime,
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{
                BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET,
                DT_CENTER, DT_HIDEPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawFocusRect, DrawTextW,
                EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetMonitorInfoW, HBRUSH, HDC, HFONT,
                InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, PAINTSTRUCT,
                PS_SOLID, RoundRect, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
            },
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            SystemServices::{SS_CENTER, SS_NOPREFIX, SS_NOTIFY},
            Threading::CreateMutexW,
        },
        UI::{
            Controls::{
                DRAWITEMSTRUCT, ODS_FOCUS, ODS_NOACCEL, ODS_NOFOCUSRECT, ODS_SELECTED, SetScrollInfo,
                SetWindowTheme, ShowScrollBar, TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0,
                TDCBF_CANCEL_BUTTON, TDCBF_CLOSE_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
                TDF_POSITION_RELATIVE_TO_WINDOW, TDF_SIZE_TO_CONTENT, TaskDialogIndirect,
            },
            HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{EnableWindow, GetFocus, IsWindowEnabled, SetFocus},
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4,
                NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
            },
            WindowsAndMessaging::*,
        },
    },
    w,
};

/// Told by the blocker's thread that there is something new to show.
const NEWS: u32 = WM_APP;
/// From the icon in the notification area.
const TRAY: u32 = WM_APP + 1;
/// From a second copy, which leaves it to this one.
const SHOW: u32 = WM_APP + 2;
/// `NIN_KEYSELECT`: the same as `NIN_SELECT`, from the keyboard.
const BY_KEY: u32 = NIN_SELECT | 1;

// The controls and the menu's items, by number.
const TITLE: usize = 100;
const DETAIL: usize = 101;
const ACTION: usize = 102;
const PROMISES: usize = 110;
const BLOCKED: usize = 120;
const BLOCKED_TODAY: usize = 121;
const BLOCKED_WEEK: usize = 122;
const BANNERS: usize = 123;
const BANNERS_TODAY: usize = 124;
const BANNERS_WEEK: usize = 125;
const BROWSERS: usize = 130;
const BROWSERS_DETAIL: usize = 131;
/// A name, a state and a button for each browser.
const BROWSER: usize = 140;
const LISTS: usize = 180;
const LISTS_DETAIL: usize = 181;
const CHOOSE: usize = 182;
const LOGIN: usize = 190;
const LOGIN_TITLE: usize = 191;
const LOGIN_DETAIL: usize = 192;
const REMOVE_TITLE: usize = 193;
const REMOVE_DETAIL: usize = 194;
const REMOVE: usize = 195;
const PROBLEM: usize = 196;
const CLOSING: usize = 197;
const LOOK: usize = 184;
const LOOK_TITLE: usize = 185;
const LOOK_DETAIL: usize = 186;
const LOOK_NOW: usize = 187;
const NEWER: usize = 188;
const DOWNLOAD: usize = 189;
const OPEN: usize = 200;

const PROMISED: [&str; 5] = [
    "Blocks ads in Chrome, Edge, Brave, Vivaldi and Firefox",
    "Reads secure pages, only on this PC",
    "Skips known banking and health sites",
    "Becomes Windows’ proxy, and leaves other apps alone",
    "Windows will ask you to trust its certificate",
];
/// The most browsers there is room for.
const MOST: usize = 6;

/// Sizes in the units of a screen at 100%.
const WIDTH: i32 = 420;
const EDGE: i32 = 20;
const INSIDE: i32 = 16;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Title,
    Number,
    Strong,
    Body,
    Quiet,
}

struct Look {
    is_dark: bool,
    dpi: i32,
    fonts: [HFONT; 4],
    background: HBRUSH,
    card: HBRUSH,
}

const fn rgb(hex: u32) -> u32 {
    (hex & 0xff) << 16 | hex & 0xff00 | hex >> 16
}

impl Look {
    fn new(dpi: i32) -> Self {
        let is_dark = is_dark();
        let font = |size: i32, weight: u32| unsafe {
            CreateFontW(
                -size * dpi / 96,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                CLEARTYPE_QUALITY.into(),
                0,
                w!("Segoe UI"),
            )
        };
        let fonts =
            [font(24, FW_SEMIBOLD), font(32, FW_SEMIBOLD), font(14, FW_SEMIBOLD), font(14, FW_NORMAL)];
        let mut look = Self { is_dark, dpi, fonts, background: null_mut(), card: null_mut() };
        // SAFETY: only numbers go in.
        (look.background, look.card) = unsafe {
            (CreateSolidBrush(look.either(0xF4F6F5, 0x1D2024)), CreateSolidBrush(look.card_color()))
        };
        look
    }

    fn either(&self, light: u32, dark: u32) -> u32 {
        rgb(if self.is_dark { dark } else { light })
    }

    // The Mac app's colours.
    fn card_color(&self) -> u32 {
        self.either(0xFFFFFF, 0x292D32)
    }
    fn text(&self) -> u32 {
        self.either(0x1C1F1E, 0xF1F3F2)
    }
    fn quiet(&self) -> u32 {
        self.either(0x5F646B, 0xA5ADB8)
    }
    fn brand(&self) -> u32 {
        self.either(0x1F7A4D, 0x4FBF86)
    }
    fn trouble(&self) -> u32 {
        self.either(0xB3462B, 0xF08A6C)
    }

    fn font(&self, kind: Kind) -> HFONT {
        self.fonts[match kind {
            Kind::Title => 0,
            Kind::Number => 1,
            Kind::Strong => 2,
            Kind::Body | Kind::Quiet => 3,
        }]
    }

    fn px(&self, size: i32) -> i32 {
        size * self.dpi / 96
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and no control uses them any more.
        unsafe {
            for font in self.fonts {
                DeleteObject(font);
            }
            DeleteObject(self.background);
            DeleteObject(self.card);
        }
    }
}

/// Lives until the program ends. Windows calls back in the middle of calls, so nothing is
/// borrowed for changing while one is made.
struct App {
    window: Cell<HWND>,
    look: RefCell<Rc<Look>>,
    view: RefCell<Rc<View>>,
    /// The control to go back to when the window is in front again.
    focus: Cell<HWND>,
    /// How far down the window shows, on a screen too low for all of it.
    scrolled: Cell<i32>,
    lists: lists::Window,
    /// The rounded boxes behind the controls.
    cards: RefCell<Vec<RECT>>,
    news: Arc<Mutex<View>>,
    orders: OnceCell<Sender<Order>>,
    blocker: Cell<Option<JoinHandle<()>>>,
    /// Sent to everyone when the taskbar starts again, without our icon.
    taskbar_started: u32,
}

fn message(text: &str) {
    // SAFETY: both texts end in a zero.
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), w!("ad150"), MB_ICONERROR | MB_OK) };
}

pub fn run() {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let is_told = |what: &str| arguments.iter().any(|argument| argument == what);
    if let [first, pid] = arguments.as_slice()
        && first == KEEP
    {
        if let Ok(places) = Places::usual() {
            keeper::keep(pid.parse().unwrap_or_default(), &places.routing());
        }
        return;
    }
    match arguments.first().map(String::as_str) {
        Some(END) => std::process::exit(setup::end(arguments.get(1).map(Path::new))),
        Some(TAKE_BACK) => std::process::exit(setup::remove(is_told(SILENT))),
        _ => {}
    }
    let in_background = is_told(IN_BACKGROUND);
    // SAFETY: the names end in a zero. The mutex is held until the program ends.
    unsafe {
        let name = class();
        let length = (0..).take_while(|&at| *name.add(at) != 0).count();
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(name, length));
        CreateMutexW(null(), 0, wide(format!(r"Local\{name}-app")).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(class(), null());
            if !in_background && !other.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(other, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(other, SHOW, 0, 0);
            }
            return;
        }
    }
    if !is_told(KEPT) {
        keeper::start();
    }
    let places = match Places::usual() {
        Ok(places) => places,
        Err(error) => return message(&format!("ad150 couldn’t start. Windows said: {error}")),
    };
    // SAFETY: the usual calls of a window's thread. `app` lives until the program ends.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hIcon: icon(1, SM_CXICON),
            hIconSm: icon(1, SM_CXSMICON),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class(),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let app: &'static App = Box::leak(Box::new(App {
            window: Cell::new(null_mut()),
            look: RefCell::new(Rc::new(Look::new(96))),
            view: RefCell::default(),
            focus: Cell::new(null_mut()),
            scrolled: Cell::new(0),
            lists: lists::Window::default(),
            cards: RefCell::default(),
            news: Arc::default(),
            orders: OnceCell::new(),
            blocker: Cell::new(None),
            taskbar_started: RegisterWindowMessageW(w!("TaskbarCreated")),
        }));
        let window = CreateWindowExW(
            0,
            class.lpszClassName,
            w!("ad150"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VSCROLL | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIDTH,
            600,
            null_mut(),
            null_mut(),
            instance,
            (&raw const *app).cast(),
        );
        if window.is_null() {
            return message("ad150 couldn’t open its window.");
        }
        app.window.set(window);
        app.make_controls();
        app.dress();
        app.tray(NIM_ADD, false);

        let (news, to) = (app.news.clone(), window as usize);
        let (orders, blocker) = blocker::run(places, is_told(STAY_OFF), move |view| {
            *news.lock().unwrap() = view.clone();
            PostMessageW(to as HWND, NEWS, 0, 0);
        });
        let _ = app.orders.set(orders);
        app.blocker.set(Some(blocker));
        if !in_background {
            app.open();
        }

        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            // Whichever of our windows it is for.
            if IsDialogMessageW(GetAncestor(message.hwnd, GA_ROOT), &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

/// One of the icons in the program (`build.rs`), in one of the system's sizes.
fn icon(number: usize, size: SYSTEM_METRICS_INDEX) -> HICON {
    // SAFETY: only numbers go in.
    let size = unsafe { GetSystemMetrics(size) };
    icon_of(number, size)
}

fn icon_of(number: usize, size: i32) -> HICON {
    // SAFETY: a number in place of a name, which is how these are called.
    unsafe { LoadImageW(GetModuleHandleW(null()), number as *const u16, IMAGE_ICON, size, size, LR_SHARED) }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows gives what each message says it does, and the pointer is the app from `run`.
    unsafe {
        if message == WM_NCCREATE {
            let made = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, made.lpCreateParams as isize);
        }
        let app = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const App).as_ref();
        app.filter(|app| !app.window.get().is_null())
            .and_then(|app| app.hear(message, wparam, lparam))
            .unwrap_or_else(|| DefWindowProcW(window, message, wparam, lparam))
    }
}

impl App {
    /// None for what is left to Windows.
    unsafe fn hear(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let window = self.window.get();
        // SAFETY: as in `procedure`.
        unsafe {
            match message {
                NEWS => {
                    let news = Rc::new(self.news.lock().unwrap().clone());
                    let old = self.view.replace(news.clone());
                    self.show();
                    self.lists.show(self);
                    // Not when the app starts with what it knew already.
                    if old.update == Update::Asking && news.newer().is_some() && IsWindowVisible(window) == 0
                    {
                        self.tray(NIM_MODIFY, true);
                    }
                }
                SHOW => self.open(),
                TRAY => match lparam as u32 & 0xffff {
                    NIN_SELECT | BY_KEY | NIN_BALLOONUSERCLICK => self.open(),
                    WM_CONTEXTMENU => self.menu(wparam),
                    _ => {}
                },
                WM_COMMAND => self.press(wparam & 0xffff, (wparam >> 16) as u32),
                // Windows forgets which control had the keyboard when another window comes in front.
                WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
                    let focus = GetFocus();
                    if IsChild(window, focus) != 0 {
                        self.focus.set(focus);
                    }
                }
                WM_SETFOCUS => self.focus(),
                // What Enter presses: the button that has the keyboard, and otherwise none.
                DM_GETDEFID => {
                    let id = GetDlgCtrlID(GetFocus()) as usize;
                    let is_button = id != 0 && !matches!(id, LOGIN | LOOK);
                    return Some(if is_button { (DC_HASDEFID << 16) as LRESULT | id as LRESULT } else { 0 });
                }
                WM_VSCROLL => self.scroll_by_bar(wparam as u32 & 0xffff),
                WM_MOUSEWHEEL => {
                    let notches = i32::from((wparam >> 16) as u16 as i16);
                    self.scroll_to(self.scrolled.get() - notches * self.look.borrow().px(60) / 120);
                }
                WM_CLOSE => _ = ShowWindow(window, SW_HIDE),
                WM_ENDSESSION if wparam != 0 => self.finish(),
                WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                    return Some(self.color(wparam as HDC, lparam as HWND) as LRESULT);
                }
                WM_DRAWITEM => self.draw_button(&*(lparam as *const DRAWITEMSTRUCT)),
                WM_PAINT => self.paint(),
                WM_ERASEBKGND => {}
                WM_DPICHANGED => {
                    let place = &*(lparam as *const RECT);
                    SetWindowPos(window, null_mut(), place.left, place.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
                    self.dress();
                }
                WM_SETTINGCHANGE => {
                    if is_dark() != self.look.borrow().is_dark {
                        self.dress();
                        self.lists.dress();
                    } else {
                        // The taskbar may have moved, and left more room or less.
                        self.arrange(&self.view.borrow().clone());
                    }
                }
                _ if message == self.taskbar_started => self.tray(NIM_ADD, false),
                _ => return None,
            }
        }
        Some(0)
    }

    fn order(&self, order: Order) {
        if let Some(orders) = self.orders.get() {
            let _ = orders.send(order);
        }
    }

    fn press(&self, id: usize, what: u32) {
        if matches!(what, BN_SETFOCUS | BN_KILLFOCUS) {
            if matches!(id, LOGIN | LOOK) {
                // SAFETY: it is our window.
                unsafe { InvalidateRect(self.window.get(), null(), 0) };
            }
            if what == BN_SETFOCUS {
                self.scroll_to_control(id);
            }
            return;
        }
        // For a menu, a button and a label alike.
        if what != BN_CLICKED {
            return;
        }
        match id {
            ACTION => {
                // The first time, the window says what Windows is about to ask.
                if self.view.borrow().is_setting_up() {
                    self.open();
                }
                self.order(Order::Toggle);
            }
            CHOOSE => self.lists.open(self),
            LOOK | LOOK_TITLE => self.order(Order::LookForUpdates(!self.view.borrow().looks_for_updates)),
            LOOK_NOW => {
                // Which is where the answer shows.
                self.open();
                self.order(Order::LookForUpdate);
            }
            DOWNLOAD => {
                let view = self.view.borrow().clone();
                let Some(release) = view.release() else { return };
                let page = wide(&release.download);
                // SAFETY: the texts end in a zero.
                unsafe {
                    ShellExecuteW(self.window.get(), w!("open"), page.as_ptr(), null(), null(), SW_SHOWNORMAL)
                };
            }
            LOGIN | LOGIN_TITLE => self.order(Order::StartAtLogin(!self.view.borrow().starts_at_login)),
            REMOVE => self.ask_to_remove(),
            OPEN => self.open(),
            QUIT => {
                self.finish();
                // Whatever question may still be open.
                std::process::exit(0);
            }
            // Escape.
            _ if id == IDCANCEL as usize => _ = unsafe { ShowWindow(self.window.get(), SW_HIDE) },
            _ if (BROWSER..BROWSER + 3 * MOST).contains(&id) => self.help_with_extension((id - BROWSER) / 3),
            _ => {}
        }
    }

    /// Lets the browsers go direct, and saves the counts.
    fn finish(&self) {
        self.tray(NIM_DELETE, false);
        // SAFETY: it is our window.
        unsafe { ShowWindow(self.window.get(), SW_HIDE) };
        self.order(Order::Quit);
        if let Some(blocker) = self.blocker.take() {
            let _ = blocker.join();
        }
    }

    fn open(&self) {
        let window = self.window.get();
        // SAFETY: it is our window.
        unsafe {
            ShowWindow(window, if IsIconic(window) != 0 { SW_RESTORE } else { SW_SHOW });
            // The window itself, or a question it has asked.
            SetForegroundWindow(GetLastActivePopup(window));
        }
    }

    // The notification area.

    /// `tells` has Windows show that there is a newer version, once.
    fn tray(&self, what: u32, tells: bool) {
        let view = self.view.borrow().clone();
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window.get(),
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY,
            hIcon: icon(if view.state == State::Blocking { 1 } else { 2 }, SM_CXSMICON),
            ..Default::default()
        };
        for (to, from) in data.szTip[..127].iter_mut().zip(view.tip().encode_utf16()) {
            *to = from;
        }
        if tells && let Some(version) = view.newer() {
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_USER;
            let title = format!("ad150 {version} is available");
            for (to, from) in data.szInfoTitle[..63].iter_mut().zip(title.encode_utf16()) {
                *to = from;
            }
            for (to, from) in data.szInfo[..255].iter_mut().zip("Open ad150 to download it.".encode_utf16()) {
                *to = from;
            }
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: `data` says how large it is.
        unsafe {
            Shell_NotifyIconW(what, &data);
            if what == NIM_ADD {
                Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
        }
    }

    /// `at` is where the icon was clicked, as two 16-bit numbers.
    fn menu(&self, at: WPARAM) {
        let view = self.view.borrow().clone();
        let window = self.window.get();
        // SAFETY: the texts end in a zero, and Windows copies them.
        unsafe {
            let menu = CreatePopupMenu();
            let add = |flags: u32, id: usize, text: &str| {
                AppendMenuW(menu, flags, id, wide(text).as_ptr());
            };
            add(MF_GRAYED, 0, view.title());
            if !view.is_setting_up() {
                add(MF_GRAYED, 0, &format!("{} blocked today", grouped(view.blocked.today)));
                add(MF_GRAYED, 0, &format!("{} cookie banners today", grouped(view.banners.today)));
            }
            add(MF_SEPARATOR, 0, "");
            add(MF_STRING, OPEN, "Open ad150");
            SetMenuDefaultItem(menu, OPEN as u32, 0);
            if let Some(action) = view.action() {
                add(MF_STRING, ACTION, action);
            }
            if !view.is_setting_up() {
                add(MF_STRING, CHOOSE, "Filter Lists…");
            }
            add(MF_SEPARATOR, 0, "");
            match view.newer() {
                Some(version) => add(MF_STRING, DOWNLOAD, &format!("Download ad150 {version}…")),
                None => add(MF_STRING, LOOK_NOW, "Check for Updates"),
            }
            add(MF_SEPARATOR, 0, "");
            add(MF_STRING, QUIT, "Quit ad150");
            // Without this, the menu would not go away when the user clicks elsewhere.
            SetForegroundWindow(window);
            let (x, y) = (at as u16 as i16, (at >> 16) as u16 as i16);
            TrackPopupMenuEx(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, x.into(), y.into(), window, null());
            DestroyMenu(menu);
        }
    }

    // The window.

    fn control(&self, id: usize) -> HWND {
        // SAFETY: only a number goes in.
        unsafe { GetDlgItem(self.window.get(), id as i32) }
    }

    fn make_controls(&self) {
        let make = |id: usize, class: *const u16, text: &str, style: u32| {
            // SAFETY: the texts end in a zero.
            unsafe {
                CreateWindowExW(
                    0,
                    class,
                    wide(text).as_ptr(),
                    WS_CHILD | style,
                    0,
                    0,
                    0,
                    0,
                    self.window.get(),
                    id as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                )
            };
        };
        let label = |id: usize, text: &str, style: u32| make(id, w!("STATIC"), text, SS_NOPREFIX | style);
        // Each says when the keyboard gets to it, so that it can be scrolled to.
        let button = |id: usize, text: &str, style: i32| {
            make(id, w!("BUTTON"), text, WS_TABSTOP | (style | BS_NOTIFY) as u32);
        };
        // Its own text cannot be light on dark, so a label shows it. Screen readers read this one. The
        // label comes first, so that its underlined letter leads here.
        let switch = |id: usize, title: usize, text: &str| {
            make(title, w!("STATIC"), text, SS_NOTIFY);
            button(id, &text.replace('&', ""), BS_CHECKBOX);
        };
        // In the order that Tab goes through them.
        label(TITLE, "", SS_CENTER);
        label(DETAIL, "", SS_CENTER);
        button(ACTION, "", BS_OWNERDRAW);
        for (at, promise) in PROMISED.iter().enumerate() {
            label(PROMISES + at, promise, 0);
        }
        label(NEWER, "", 0);
        button(DOWNLOAD, "&Download…", BS_PUSHBUTTON);
        for (id, text) in [
            (BLOCKED, "Blocked today"),
            (BLOCKED_TODAY, "0"),
            (BLOCKED_WEEK, ""),
            (BANNERS, "Cookie banners today"),
            (BANNERS_TODAY, "0"),
            (BANNERS_WEEK, ""),
            (BROWSERS, "Browsers"),
            (BROWSERS_DETAIL, "An extension also refuses cookie banners. It is optional."),
        ] {
            label(id, text, 0);
        }
        for browser in 0..MOST {
            label(BROWSER + 3 * browser, "", 0);
            label(BROWSER + 3 * browser + 1, "", 0);
            button(BROWSER + 3 * browser + 2, "", BS_PUSHBUTTON);
        }
        label(LISTS, "Filter lists", 0);
        label(LISTS_DETAIL, "", 0);
        button(CHOOSE, "&Choose…", BS_PUSHBUTTON);
        switch(LOGIN, LOGIN_TITLE, "&Start when you sign in");
        label(LOGIN_DETAIL, "Without this, blocking stops when this PC restarts, until you open ad150.", 0);
        switch(LOOK, LOOK_TITLE, "&Look for new versions");
        label(LOOK_DETAIL, "", 0);
        button(LOOK_NOW, "Check &Now", BS_PUSHBUTTON);
        label(REMOVE_TITLE, "Remove ad150 from this PC", 0);
        label(REMOVE_DETAIL, "Takes away its certificate and settings in Windows.", 0);
        button(REMOVE, "Re&move…", BS_PUSHBUTTON);
        label(PROBLEM, "", 0);
        label(CLOSING, "When you close this window, ad150 stays by the clock.", SS_CENTER);
        // For buttons whose text only makes sense beside what is next to them.
        names::name(self.control(CHOOSE), "Choose filter lists");
        names::name(self.control(REMOVE), "Remove ad150 from this PC");
        names::name(self.control(LOOK_NOW), "Check for a new version now");
    }

    fn kind(id: usize) -> Kind {
        match id {
            TITLE => Kind::Title,
            BLOCKED_TODAY | BANNERS_TODAY => Kind::Number,
            BROWSERS | LISTS | REMOVE_TITLE | LOGIN_TITLE | LOOK_TITLE | NEWER => Kind::Strong,
            DETAIL | BLOCKED | BLOCKED_WEEK | BANNERS | BANNERS_WEEK | LISTS_DETAIL | BROWSERS_DETAIL
            | LOGIN_DETAIL | LOOK_DETAIL | REMOVE_DETAIL | CLOSING => Kind::Quiet,
            _ if (BROWSER..BROWSER + 3 * MOST).contains(&id) && (id - BROWSER) % 3 == 1 => Kind::Quiet,
            _ => Kind::Body,
        }
    }

    /// Fits everything to the screen's scale, and to light or dark.
    fn dress(&self) {
        let window = self.window.get();
        // SAFETY: they are our windows. The old look goes once no control uses its fonts.
        unsafe {
            let look = Rc::new(Look::new(dpi(window)));
            let _old = self.look.replace(look.clone());
            let dark = i32::from(look.is_dark);
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                size_of::<i32>() as u32,
            );
            let theme = if look.is_dark { w!("DarkMode_Explorer") } else { null() };
            // For the scroll bar.
            SetWindowTheme(window, theme, null());
            let mut child = GetWindow(window, GW_CHILD);
            while !child.is_null() {
                let id = GetDlgCtrlID(child) as usize;
                SendMessageW(child, WM_SETFONT, look.font(Self::kind(id)) as WPARAM, 1);
                SetWindowTheme(child, theme, null());
                child = GetWindow(child, GW_HWNDNEXT);
            }
            self.show();
            InvalidateRect(window, null(), 1);
        }
    }

    /// Changes only what differs, so that nothing flickers.
    fn set(&self, id: usize, text: &str) {
        self.set_changed(id, text);
    }

    /// Whether it was another text before.
    fn set_changed(&self, id: usize, text: &str) -> bool {
        set_text(self.control(id), text)
    }

    fn show(&self) {
        let view = self.view.borrow().clone();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |now| now.as_secs());
        self.set(TITLE, view.title());
        self.set(DETAIL, &view.detail());
        if let Some(action) = view.action() {
            self.set(ACTION, &format!("&{action}"));
        }
        let count = |today: usize, week: usize, counts: Counts| {
            self.set(today, &grouped(counts.today));
            self.set(week, &format!("{} in 7 days", grouped(counts.week)));
        };
        count(BLOCKED_TODAY, BLOCKED_WEEK, view.blocked);
        count(BANNERS_TODAY, BANNERS_WEEK, view.banners);
        for (at, browser) in view.browsers.iter().take(MOST).enumerate() {
            let help = if browser.is_protected { "Add &Extension…" } else { "Not Support&ed…" };
            if self.set_changed(BROWSER + 3 * at + 2, help)
                | self.set_changed(BROWSER + 3 * at, &browser.name)
            {
                let name = match browser.is_protected {
                    true => format!("Add ad150’s extension to {}", browser.name),
                    false => format!("{} is not supported", browser.name),
                };
                names::name(self.control(BROWSER + 3 * at + 2), &name);
            }
            self.set(BROWSER + 3 * at + 1, &view.browser_status(browser));
        }
        self.set(LISTS_DETAIL, &view.list_summary(now));
        self.set(LOOK_DETAIL, &view.update_summary());
        self.set(NEWER, &format!("ad150 {} is available", view.newer().unwrap_or_default()));
        self.set(PROBLEM, view.problem.as_deref().unwrap_or_default());
        // SAFETY: they are our controls.
        unsafe {
            EnableWindow(self.control(LOOK_NOW), (view.update != Update::Asking).into());
            SendMessageW(self.control(LOGIN), BM_SETCHECK, view.starts_at_login.into(), 0);
            SendMessageW(self.control(LOOK), BM_SETCHECK, view.looks_for_updates.into(), 0);
        }
        self.arrange(&view);
        self.tray(NIM_MODIFY, false);
    }

    fn arrange(&self, view: &View) {
        let look = self.look.borrow().clone();
        let window = self.window.get();
        let mut shown = Vec::new();
        let mut cards = Vec::new();
        let (left, right) = (EDGE + INSIDE, WIDTH - EDGE - INSIDE);
        let mut place =
            |id: usize, x: i32, y: i32, width: i32, height: i32| shown.push((id, x, y, width, height));

        // Below the picture, which `paint` draws.
        place(TITLE, EDGE, 108, WIDTH - 2 * EDGE, 34);
        // Two lines, so that the window keeps its size.
        place(DETAIL, EDGE + 10, 146, WIDTH - 2 * EDGE - 20, 40);
        if view.action().is_some() {
            place(ACTION, (WIDTH - 180) / 2, 196, 180, 36);
        }
        let mut y = 252;
        let mut card = |from: i32, to: i32| {
            cards.push(RECT { left: EDGE, top: from, right: WIDTH - EDGE, bottom: to });
            to + 12
        };
        if view.newer().is_some() {
            place(NEWER, left, y + 14, right - left - 120, 20);
            place(DOWNLOAD, right - 110, y + 10, 110, 28);
            y = card(y, y + 48);
        }
        if view.is_setting_up() {
            for at in 0..PROMISED.len() {
                place(PROMISES + at, left, y + 14 + 28 * at as i32, right - left, 20);
            }
            y = card(y, y + 20 + 28 * PROMISED.len() as i32);
        } else {
            let half = (right - left) / 2;
            let columns = if view.counts_banners() { 2 } else { 1 };
            for (x, first) in [(left, BLOCKED), (left + half, BANNERS)].into_iter().take(columns) {
                place(first, x, y + 12, half, 20);
                place(first + 1, x, y + 30, half, 44);
                place(first + 2, x, y + 74, half, 20);
            }
            y = card(y, y + 106);

            let from = y;
            place(BROWSERS, left, y + 12, right - left, 20);
            y += 36;
            for (at, browser) in view.browsers.iter().take(MOST).enumerate() {
                let id = BROWSER + 3 * at;
                place(id, left, y + 4, 200, 20);
                place(id + 1, left, y + 24, right - left - 140, 20);
                // Nothing to add once it has been heard from, on or off.
                if (browser.extension.is_none() && View::takes_extension(browser)) || !browser.is_protected {
                    place(id + 2, right - 130, y + 10, 130, 28);
                }
                y += 48;
            }
            if view.browsers.iter().any(|browser| {
                browser.is_protected && browser.extension.is_none() && View::takes_extension(browser)
            }) {
                place(BROWSERS_DETAIL, left, y + 4, right - left, 20);
                y += 24;
            }
            place(LISTS, left, y + 12, 200, 20);
            place(LISTS_DETAIL, left, y + 32, right - left - 100, 20);
            place(CHOOSE, right - 90, y + 18, 90, 28);
            y = card(from, y + 64);

            let from = y;
            place(LOGIN, left, y + 13, 14, 18); // As wide as the box, without its text.
            place(LOGIN_TITLE, left + 24, y + 12, right - left - 24, 20);
            place(LOGIN_DETAIL, left + 24, y + 35, right - left - 24, 40);
            y += 76;
            place(LOOK, left, y + 9, 14, 18);
            place(LOOK_TITLE, left + 24, y + 8, right - left - 134, 20);
            place(LOOK_DETAIL, left + 24, y + 31, right - left - 134, 40);
            place(LOOK_NOW, right - 100, y + 14, 100, 28);
            y += 72;
            place(REMOVE_TITLE, left, y + 8, 230, 20);
            place(REMOVE_DETAIL, left, y + 28, right - left - 100, 40);
            place(REMOVE, right - 90, y + 14, 90, 28);
            y = card(from, y + 74);
        }
        if view.problem.is_some() {
            place(PROBLEM, left, y, right - left, 40);
            y += 48;
        }
        place(CLOSING, EDGE, y, WIDTH - 2 * EDGE, 20);
        y += 36;

        for card in &mut cards {
            for side in [&mut card.left, &mut card.top, &mut card.right, &mut card.bottom] {
                *side = look.px(*side);
            }
        }
        let up = self.fit(look.px(y));
        for card in &mut cards {
            card.top -= up;
            card.bottom -= up;
        }
        // SAFETY: they are our windows.
        unsafe {
            let focus = GetFocus();
            let mut child = GetWindow(window, GW_CHILD);
            while !child.is_null() {
                let id = GetDlgCtrlID(child) as usize;
                match shown.iter().find(|(shown, ..)| *shown == id) {
                    Some(&(_, x, y, width, height)) => {
                        let [x, y, width, height] = [x, y, width, height].map(|size| look.px(size));
                        SetWindowPos(
                            child,
                            null_mut(),
                            x,
                            y - up,
                            width,
                            height,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        ShowWindow(child, SW_SHOWNA);
                    }
                    None => {
                        if child == focus {
                            // It gets the keyboard back if it returns before the user presses another key.
                            self.focus.set(child);
                            ShowWindow(child, SW_HIDE);
                            SetFocus(window);
                        }
                        ShowWindow(child, SW_HIDE);
                    }
                }
                child = GetWindow(child, GW_HWNDNEXT);
            }
            if GetFocus() == window {
                self.focus();
            }
        }
        self.cards.replace(cards);
        // SAFETY: it is our window.
        unsafe { InvalidateRect(window, null(), 0) };
    }

    /// Makes the window high enough for `height`, or as high as the screen has room for, and then with a
    /// scroll bar. Gives how far it is scrolled.
    fn fit(&self, height: i32) -> i32 {
        let look = self.look.borrow().clone();
        let window = self.window.get();
        // SAFETY: it is our window, and each structure says how large it is.
        unsafe {
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
            let room = screen.rcWork;
            let style = GetWindowLongPtrW(window, GWL_STYLE) as u32 & !WS_VSCROLL;
            let mut size = RECT { left: 0, top: 0, right: look.px(WIDTH), bottom: height };
            AdjustWindowRectExForDpi(&mut size, style, 0, 0, look.dpi as u32);
            let (mut wide, whole) = (size.right - size.left, size.bottom - size.top);
            let high = whole.min(room.bottom - room.top);
            let page = height - (whole - high);
            let is_cut = high < whole;
            if is_cut {
                wide += GetSystemMetricsForDpi(SM_CXVSCROLL, look.dpi as u32);
            }
            let scrolled = self.scrolled.get().clamp(0, height - page);
            self.scrolled.set(scrolled);
            let bar = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: height - 1,
                nPage: page as u32,
                nPos: scrolled,
                nTrackPos: 0,
            };
            SetScrollInfo(window, SB_VERT, &bar, 1);
            ShowScrollBar(window, SB_VERT, is_cut.into());
            let mut now = RECT::default();
            GetWindowRect(window, &mut now);
            // Not below the bottom of the screen.
            let top = now.top.min(room.bottom - high).max(room.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            if (now.right - now.left, now.bottom - now.top, now.top) != (wide, high, top)
                && IsIconic(window) == 0
            {
                SetWindowPos(window, null_mut(), now.left, top, wide, high, flags);
            }
            scrolled
        }
    }

    fn scroll_to(&self, place: i32) {
        let before = self.scrolled.replace(place);
        self.arrange(&self.view.borrow().clone());
        if self.scrolled.get() != before {
            // SAFETY: it is our window.
            unsafe { InvalidateRect(self.window.get(), null(), 1) };
        }
    }

    fn scroll_by_bar(&self, what: u32) {
        let mut bar =
            SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
        // SAFETY: it is our window, and the structure says how large it is.
        unsafe { GetScrollInfo(self.window.get(), SB_VERT, &mut bar) };
        let (line, page) = (self.look.borrow().px(30), bar.nPage as i32);
        self.scroll_to(match what as SCROLLBAR_COMMAND {
            SB_LINEUP => bar.nPos - line,
            SB_LINEDOWN => bar.nPos + line,
            SB_PAGEUP => bar.nPos - page,
            SB_PAGEDOWN => bar.nPos + page,
            SB_THUMBTRACK | SB_THUMBPOSITION => bar.nTrackPos,
            SB_TOP => 0,
            SB_BOTTOM => bar.nMax,
            _ => return,
        });
    }

    /// Has the control in sight, with a little around it.
    fn scroll_to_control(&self, id: usize) {
        let window = self.window.get();
        let edge = self.look.borrow().px(24);
        let (mut control, mut all, mut corner) = (RECT::default(), RECT::default(), POINT::default());
        // SAFETY: they are our windows, and there is somewhere for each result.
        unsafe {
            GetWindowRect(self.control(id), &mut control);
            GetClientRect(window, &mut all);
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(window, &mut corner);
        }
        let (top, bottom) = (control.top - corner.y - edge, control.bottom - corner.y + edge);
        if top < 0 {
            self.scroll_to(self.scrolled.get() + top);
        } else if bottom > all.bottom {
            self.scroll_to(self.scrolled.get() + bottom - all.bottom);
        }
    }

    /// Gives the keyboard to the control that had it, or else to the first.
    fn focus(&self) {
        // SAFETY: they are our windows.
        unsafe {
            let window = self.window.get();
            let can_have_it = |control: HWND| {
                !control.is_null() && IsWindowVisible(control) != 0 && IsWindowEnabled(control) != 0
            };
            let main = self.control(ACTION);
            let before = self.focus.get();
            if can_have_it(before) {
                SetFocus(before);
            } else if can_have_it(main) {
                SetFocus(main);
            } else if before.is_null()
                && IsWindowVisible(window) != 0
                && self.view.borrow().action().is_some()
            {
                SetFocus(GetNextDlgTabItem(window, null_mut(), 0));
            }
        }
    }

    fn paint(&self) {
        let look = self.look.borrow().clone();
        let window = self.window.get();
        // SAFETY: what is made here is deleted here, after something else is selected.
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let to = BeginPaint(window, &mut paint);
            let mut all = RECT::default();
            GetClientRect(window, &mut all);
            FillRect(to, &all, look.background);
            let pen = CreatePen(PS_SOLID, 1, look.either(0xDFE4E1, 0x363B41));
            let (old_pen, old_brush) = (SelectObject(to, pen), SelectObject(to, look.card));
            let round = look.px(16);
            for card in self.cards.borrow().iter() {
                RoundRect(to, card.left, card.top, card.right, card.bottom, round, round);
            }
            SelectObject(to, old_pen);
            SelectObject(to, old_brush);
            DeleteObject(pen);

            let is_off = matches!(
                self.view.borrow().state,
                State::Paused | State::Bypassed(_) | State::Failed(_) | State::Removing
            );
            let size = look.px(76);
            let icon = icon_of(if is_off { 2 } else { 1 }, size);
            let top = look.px(20) - self.scrolled.get();
            DrawIconEx(to, (all.right - size) / 2, top, icon, size, size, 0, null_mut(), DI_NORMAL);

            for (switch, title) in [(LOGIN, LOGIN_TITLE), (LOOK, LOOK_TITLE)] {
                if GetFocus() != self.control(switch) {
                    continue;
                }
                let mut label = RECT::default();
                GetWindowRect(self.control(title), &mut label);
                let mut corner = POINT { x: label.left, y: label.top };
                windows_sys::Win32::Graphics::Gdi::ScreenToClient(window, &mut corner);
                let edge = look.px(3);
                let around = RECT {
                    left: corner.x - look.px(24) - edge,
                    top: corner.y - edge,
                    right: corner.x + label.right - label.left + edge,
                    bottom: corner.y + label.bottom - label.top + edge,
                };
                SetTextColor(to, look.text());
                DrawFocusRect(to, &around);
            }
            EndPaint(window, &paint);
        }
    }

    /// The colours of a label, and what is behind it.
    fn color(&self, to: HDC, control: HWND) -> HBRUSH {
        let look = self.look.borrow().clone();
        // SAFETY: Windows gives both for this.
        unsafe {
            let id = GetDlgCtrlID(control) as usize;
            SetBkMode(to, TRANSPARENT as i32);
            let is_filtered = (BROWSER..BROWSER + 3 * MOST).contains(&id) && (id - BROWSER) % 3 == 1 && {
                let view = self.view.borrow();
                view.browsers.get((id - BROWSER) / 3).is_some_and(|it| view.is_filtered(it))
            };
            SetTextColor(
                to,
                match Self::kind(id) {
                    _ if id == PROBLEM => look.trouble(),
                    _ if is_filtered => look.brand(),
                    Kind::Quiet => look.quiet(),
                    _ => look.text(),
                },
            );
            if matches!(id, TITLE | DETAIL | ACTION | PROBLEM | CLOSING) {
                look.background
            } else {
                look.card
            }
        }
    }

    /// The main button, as the Mac app has it.
    fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let look = self.look.borrow().clone();
        let is_quiet = self.view.borrow().state == State::Blocking;
        let is_pressed = item.itemState & ODS_SELECTED != 0;
        let (fill, text) = match is_quiet {
            true if is_pressed => (look.either(0xD5DBD8, 0x434950), look.text()),
            true => (look.either(0xE3E8E5, 0x363B41), look.text()),
            false if is_pressed => (rgb(0x175E3B), rgb(0xFFFFFF)),
            false => (rgb(0x1F7A4D), rgb(0xFFFFFF)),
        };
        let mut place = item.rcItem;
        let mut words = [0u16; 64];
        // SAFETY: what is made here is deleted here, after something else is selected.
        unsafe {
            FillRect(item.hDC, &place, look.background);
            let (brush, pen) = (CreateSolidBrush(fill), CreatePen(PS_SOLID, 1, fill));
            let old = [SelectObject(item.hDC, brush), SelectObject(item.hDC, pen)];
            RoundRect(item.hDC, place.left, place.top, place.right, place.bottom, place.bottom, place.bottom);
            let old_font = SelectObject(item.hDC, look.font(Kind::Strong));
            SetBkMode(item.hDC, TRANSPARENT as i32);
            SetTextColor(item.hDC, text);
            let length = GetWindowTextW(item.hwndItem, words.as_mut_ptr(), words.len() as i32);
            // The underlined letter shows only once the user has pressed Alt, as in other buttons.
            let hides = if item.itemState & ODS_NOACCEL != 0 { DT_HIDEPREFIX } else { 0 };
            let format = DT_CENTER | DT_VCENTER | DT_SINGLELINE | hides;
            DrawTextW(item.hDC, words.as_ptr(), length, &mut place, format);
            if item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0 {
                let edge = look.px(5);
                let inside = RECT {
                    left: place.left + 2 * edge,
                    top: place.top + edge,
                    right: place.right - 2 * edge,
                    bottom: place.bottom - edge,
                };
                DrawFocusRect(item.hDC, &inside);
            }
            for before in old.into_iter().chain([old_font]) {
                SelectObject(item.hDC, before);
            }
            DeleteObject(brush);
            DeleteObject(pen);
        }
    }

    // Dialogs.

    fn ask_to_remove(&self) {
        let chosen = self.dialog(
            self.window.get(),
            "Remove ad150 from this PC?",
            "Ads will come back. Windows will ask before it deletes ad150’s certificate.\n\nYour counts and choices stay. If you added ad150’s extension to a browser, remove it there yourself.",
            &[(REMOVE, "&Remove")],
        );
        if chosen == REMOVE as i32 {
            self.order(Order::Remove);
        }
    }

    /// Opens the extension's page in the Chrome Web Store, in that browser and not the default one.
    fn help_with_extension(&self, browser: usize) {
        let Some(browser) = self.view.borrow().browsers.get(browser).cloned() else {
            return;
        };
        let name = &browser.name;
        if !browser.is_protected {
            self.dialog(
                self.window.get(),
                &format!("ad150 can’t work with this copy of {name}"),
                &format!("It was installed for you only, where any program you run can change it. ad150 decrypts pages for a browser, so it has to be sure which one it is.\n\nInstall {name} for all users of this PC, from its maker’s website. Windows asks for an administrator then."),
                &[],
            );
            return;
        }
        let known = KNOWN.iter().find(|(known, ..)| known == name);
        let Some(program) = known.and_then(|(_, program, _)| installed(program)) else {
            return;
        };
        if name == "Microsoft Edge" {
            let chosen = self.dialog(
                self.window.get(),
                "Edge asks something first",
                "The extension is in the Chrome Web Store. When its page opens in Edge, choose Allow extensions from other stores at the top, and then Get.",
                &[(STORE_PAGE, "&Open Store Page")],
            );
            if chosen != STORE_PAGE as i32 {
                return;
            }
        }
        // SAFETY: the texts end in a zero.
        unsafe {
            ShellExecuteW(
                self.window.get(),
                w!("open"),
                wide(program).as_ptr(),
                wide(STORE).as_ptr(),
                null(),
                SW_SHOWNORMAL,
            )
        };
    }

    /// Returns the button that closed it.
    fn dialog(&self, owner: HWND, title: &str, text: &str, buttons: &[(usize, &str)]) -> i32 {
        let texts: Vec<_> = buttons.iter().map(|(_, text)| wide(text)).collect();
        let buttons: Vec<_> = buttons
            .iter()
            .zip(&texts)
            .map(|((id, _), text)| TASKDIALOG_BUTTON { nButtonID: *id as i32, pszButtonText: text.as_ptr() })
            .collect();
        let (title, text) = (wide(title), wide(text));
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: owner,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW | TDF_SIZE_TO_CONTENT,
            dwCommonButtons: if buttons.is_empty() { TDCBF_CLOSE_BUTTON } else { TDCBF_CANCEL_BUTTON },
            pszWindowTitle: w!("ad150"),
            Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: null() },
            pszMainInstruction: title.as_ptr(),
            pszContent: text.as_ptr(),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            // Nothing that cannot be undone goes by itself with Enter.
            nDefaultButton: if buttons.is_empty() { 0 } else { IDCANCEL },
            ..Default::default()
        };
        let mut chosen = 0;
        // SAFETY: what `config` points to outlives the call.
        unsafe { TaskDialogIndirect(&config, &mut chosen, null_mut(), null_mut()) };
        chosen
    }
}

fn dpi(window: HWND) -> i32 {
    // For trying other scales than the screen's.
    #[cfg(debug_assertions)]
    if let Some(dpi) = std::env::var("AD150_DPI").ok().and_then(|dpi| dpi.parse().ok()) {
        return dpi;
    }
    // SAFETY: it is our window.
    unsafe { GetDpiForWindow(window) as i32 }
}

fn text_of(control: HWND) -> String {
    // SAFETY: the length given is that of `text`.
    unsafe {
        let mut text = vec![0u16; GetWindowTextLengthW(control) as usize + 1];
        let length = GetWindowTextW(control, text.as_mut_ptr(), text.len() as i32) as usize;
        String::from_utf16_lossy(&text[..length])
    }
}

/// Whether it was another text before.
fn set_text(control: HWND, text: &str) -> bool {
    let differs = text_of(control) != text;
    if differs {
        // SAFETY: the text ends in a zero.
        unsafe { SetWindowTextW(control, wide(text).as_ptr()) };
    }
    differs
}

const STORE_PAGE: usize = 300;
/// The one that does cookie banners only (`store/`).
const STORE: &str = "https://chromewebstore.google.com/detail/bfeppbdanakpgkkbpnhligglmhcjjnji";
