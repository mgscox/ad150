//! The window with the filter lists: a switch for each, and the user's own to add and remove. The
//! words are the Mac app's.

use super::{App, Kind, Look, dpi, names, set_text, text_of};
use ad150_windows::{
    blocker::Order,
    view::{State, View},
    wide,
};
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    ptr::{null, null_mut},
    rc::Rc,
    time::SystemTime,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{
                DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW, FillRect, GetMonitorInfoW, HDC,
                InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SelectObject,
                SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
            },
        },
        System::{LibraryLoader::GetModuleHandleW, SystemServices::*},
        UI::{
            Controls::{Dialogs::*, *},
            HiDpi::AdjustWindowRectExForDpi,
            Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus, VK_DELETE},
            WindowsAndMessaging::*,
        },
    },
    w,
};

const LIST: usize = 400;
const SUMMARY: usize = 401;
const REMOVE: usize = 402;
const UPDATE: usize = 403;
const ADD_TITLE: usize = 404;
const ADDRESS: usize = 405;
const ADD: usize = 406;
const ADD_DETAIL: usize = 407;
const ADD_FILE: usize = 408;
const PROBLEM: usize = 409;
const CLOSE: usize = IDCANCEL as usize;

/// The two parts of the list.
const OWN: i32 = 1;
const INCLUDED: i32 = 2;
const PARTS: [(i32, &str); 2] = [(OWN, "Your lists"), (INCLUDED, "Included")];

const WIDTH: i32 = 460;
const EDGE: i32 = 16;
/// Of the list, if the screen has room for it, and the least that is of any use.
const HEIGHT: i32 = 330;
const LEAST: i32 = 100;

#[derive(Default)]
pub struct Window {
    window: Cell<HWND>,
    look: RefCell<Option<Rc<Look>>>,
    /// The names of the lists, in the order shown.
    rows: RefCell<Vec<String>>,
    /// We are changing the list, and not the user.
    is_filling: Cell<bool>,
    /// An address was sent off, to be cleared if it is taken.
    is_adding: Cell<bool>,
    focus: Cell<HWND>,
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: as for the main window.
    unsafe {
        if message == WM_NCCREATE {
            let made = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, made.lpCreateParams as isize);
        }
        let app = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const App).as_ref();
        app.filter(|app| app.lists.window.get() == window)
            .and_then(|app| app.lists.hear(app, message, wparam, lparam))
            .unwrap_or_else(|| DefWindowProcW(window, message, wparam, lparam))
    }
}

impl Window {
    fn control(&self, id: usize) -> HWND {
        // SAFETY: only a number goes in.
        unsafe { GetDlgItem(self.window.get(), id as i32) }
    }

    fn send(&self, id: usize, message: u32, wparam: usize, lparam: isize) -> isize {
        // SAFETY: what is pointed to outlives the call, as each caller sees to.
        unsafe { SendMessageW(self.control(id), message, wparam, lparam) }
    }

    pub fn open(&self, app: &App) {
        if self.window.get().is_null() {
            self.make(app);
        }
        let window = self.window.get();
        // SAFETY: it is our window.
        unsafe {
            ShowWindow(window, if IsIconic(window) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(GetLastActivePopup(window));
        }
    }

    fn make(&self, app: &App) {
        // SAFETY: the usual calls to make a window. The texts end in a zero, and the app outlives it.
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hIcon: super::icon(1, SM_CXICON),
                hIconSm: super::icon(1, SM_CXSMICON),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: w!("ad150-lists"),
                ..Default::default()
            };
            // Fails the second time, which is as well.
            RegisterClassExW(&class);
            let mut main = RECT::default();
            GetWindowRect(app.window.get(), &mut main);
            let window = CreateWindowExW(
                0,
                class.lpszClassName,
                w!("Filter Lists"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
                main.left + 40,
                main.top + 40,
                WIDTH,
                500,
                app.window.get(),
                null_mut(),
                instance,
                (&raw const *app).cast(),
            );
            if window.is_null() {
                return;
            }
            self.window.set(window);
            let make = |id: usize, class: *const u16, text: &str, style: u32, edge: u32| {
                CreateWindowExW(
                    edge,
                    class,
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    0,
                    0,
                    0,
                    0,
                    window,
                    id as HMENU,
                    instance,
                    null(),
                );
            };
            let button = |id: usize, text: &str| make(id, w!("BUTTON"), text, WS_TABSTOP, 0);
            let label = |id: usize, text: &str, style: u32| make(id, w!("STATIC"), text, style, 0);
            // In the order that Tab goes through them.
            let style = LVS_REPORT | LVS_SINGLESEL | LVS_NOCOLUMNHEADER | LVS_SHOWSELALWAYS;
            make(LIST, w!("SysListView32"), "", WS_TABSTOP | WS_BORDER | style, 0);
            button(REMOVE, "&Remove…");
            label(SUMMARY, "", SS_NOPREFIX);
            button(UPDATE, "&Update Now");
            // Just before the box, so that its underlined letter leads there and screen readers say it.
            label(ADD_TITLE, "Add a list &from a URL", 0);
            make(ADDRESS, w!("EDIT"), "", WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32, 0);
            button(ADD, "&Add");
            label(ADD_DETAIL, "ad150 keeps it up to date.", SS_NOPREFIX);
            button(ADD_FILE, "Add from a Fi&le…");
            label(PROBLEM, "", SS_NOPREFIX);
            button(CLOSE, "Close");
            names::name(self.control(LIST), "Filter lists");
            names::name(self.control(REMOVE), "Remove the selected list");
            names::name(self.control(UPDATE), "Update the filter lists now");
            names::name(self.control(ADD), "Add the list at this URL");
            self.send(ADDRESS, EM_SETCUEBANNER, 1, w!("https://") as isize);

            let more = LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
            self.send(LIST, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, more as isize);
            for column in 0..2 {
                let column = LVCOLUMNW { mask: LVCF_SUBITEM, iSubItem: column, ..Default::default() };
                self.send(LIST, LVM_INSERTCOLUMNW, column.iSubItem as usize, (&raw const column) as isize);
            }
            self.send(LIST, LVM_ENABLEGROUPVIEW, 1, 0);
            for (id, title) in PARTS {
                let mut title = wide(title);
                let group = LVGROUP {
                    cbSize: size_of::<LVGROUP>() as u32,
                    mask: LVGF_HEADER | LVGF_GROUPID,
                    pszHeader: title.as_mut_ptr(),
                    iGroupId: id,
                    ..Default::default()
                };
                self.send(LIST, LVM_INSERTGROUP, usize::MAX, (&raw const group) as isize);
            }
            self.dress();
            self.show(app);
            SetFocus(self.control(LIST));
        }
    }

    /// Fits everything to the screen's scale, and to light or dark.
    pub fn dress(&self) {
        let window = self.window.get();
        if window.is_null() {
            return;
        }
        let look = Rc::new(Look::new(dpi(window)));
        let _old = self.look.replace(Some(look.clone()));
        // SAFETY: they are our windows. The old look goes once no control uses its fonts.
        unsafe {
            let dark = i32::from(look.is_dark);
            let size = size_of::<i32>() as u32;
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                size,
            );
            let mut child = GetWindow(window, GW_CHILD);
            while !child.is_null() {
                let id = GetDlgCtrlID(child) as usize;
                let kind = if id == ADD_TITLE { Kind::Strong } else { Kind::Body };
                SendMessageW(child, WM_SETFONT, look.font(kind) as WPARAM, 1);
                let theme = if id == ADDRESS { w!("DarkMode_CFD") } else { w!("DarkMode_Explorer") };
                SetWindowTheme(child, if look.is_dark { theme } else { null() }, null());
                child = GetWindow(child, GW_HWNDNEXT);
            }
        }
        self.send(LIST, LVM_SETBKCOLOR, 0, look.card_color() as isize);
        self.send(LIST, LVM_SETTEXTBKCOLOR, 0, look.card_color() as isize);
        self.send(LIST, LVM_SETTEXTCOLOR, 0, look.text() as isize);
        self.arrange(&look);
        // SAFETY: it is our window.
        unsafe { InvalidateRect(window, null(), 1) };
    }

    fn arrange(&self, look: &Look) {
        let window = self.window.get();
        // What goes under the list.
        const UNDER: i32 = 214;
        // SAFETY: they are our windows, and each structure says how large it is.
        unsafe {
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
            let room = screen.rcWork;
            let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
            let mut frame = RECT::default();
            AdjustWindowRectExForDpi(&mut frame, style, 0, 0, look.dpi as u32);
            let around = frame.bottom - frame.top + look.px(EDGE + UNDER);
            let list = look.px(HEIGHT).min(room.bottom - room.top - around).max(look.px(LEAST));

            let right = WIDTH - EDGE;
            let place = |id: usize, x: i32, below: i32, width: i32, height: i32| {
                let [x, below, width, height] = [x, below, width, height].map(|size| look.px(size));
                let y = look.px(EDGE) + list + below;
                SetWindowPos(
                    self.control(id),
                    null_mut(),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            };
            let (x, width) = (look.px(EDGE), look.px(right - EDGE));
            SetWindowPos(self.control(LIST), null_mut(), x, x, width, list, SWP_NOZORDER | SWP_NOACTIVATE);
            place(SUMMARY, EDGE, 14, 210, 20);
            place(REMOVE, right - 206, 10, 90, 28);
            place(UPDATE, right - 110, 10, 110, 28);
            place(ADD_TITLE, EDGE, 54, right - EDGE, 20);
            place(ADDRESS, EDGE, 78, right - EDGE - 98, 26);
            place(ADD, right - 90, 77, 90, 28);
            place(ADD_DETAIL, EDGE, 112, 200, 20);
            place(ADD_FILE, right - 140, 111, 140, 28);
            place(PROBLEM, EDGE, 146, right - EDGE - 98, 60);
            place(CLOSE, right - 90, 170, 90, 28);

            // The switch and the scroll bar take some of the width.
            let columns = width - GetSystemMetrics(SM_CXVSCROLL).max(look.px(17)) - look.px(4);
            let first = columns * 55 / 100;
            self.send(LIST, LVM_SETCOLUMNWIDTH, 0, first as isize);
            self.send(LIST, LVM_SETCOLUMNWIDTH, 1, (columns - first) as isize);

            let mut now = RECT::default();
            GetWindowRect(window, &mut now);
            let (wide, high) = (frame.right - frame.left + look.px(WIDTH), around + list);
            let top = now.top.min(room.bottom - high).max(room.top);
            let left = now.left.min(room.right - wide).max(room.left);
            SetWindowPos(window, null_mut(), left, top, wide, high, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Changes only what differs, so that the user keeps their place.
    pub fn show(&self, app: &App) {
        if self.window.get().is_null() {
            return;
        }
        let view = app.view.borrow().clone();
        self.is_filling.set(true);
        self.fill(&view);
        self.is_filling.set(false);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |now| now.as_secs());
        set_text(self.control(SUMMARY), &view.list_summary(now));
        set_text(self.control(PROBLEM), view.lists.problem.as_deref().unwrap_or_default());
        if self.is_adding.replace(false) && view.lists.problem.is_none() {
            set_text(self.control(ADDRESS), "");
        }
        self.enable(UPDATE, view.state == State::Blocking && !view.lists.are_updating);
        self.enable(REMOVE, self.selected_own(&view).is_some());
    }

    /// The keyboard does not stay on a button that can no longer be pressed.
    fn enable(&self, id: usize, can_press: bool) {
        // SAFETY: they are our controls.
        unsafe {
            if !can_press && GetFocus() == self.control(id) {
                SetFocus(self.control(LIST));
            }
            EnableWindow(self.control(id), can_press.into());
        }
    }

    fn fill(&self, view: &View) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |now| now.as_secs());
        let lists = &view.lists.all;
        let names: Vec<_> = lists.iter().map(|list| list.name.clone()).collect();
        if *self.rows.borrow() != names {
            self.send(LIST, LVM_DELETEALLITEMS, 0, 0);
            for (at, list) in lists.iter().enumerate() {
                let item = LVITEMW {
                    mask: LVIF_GROUPID,
                    iItem: at as i32,
                    iGroupId: if list.is_own { OWN } else { INCLUDED },
                    ..Default::default()
                };
                self.send(LIST, LVM_INSERTITEMW, 0, (&raw const item) as isize);
            }
            self.rows.replace(names);
            // Where the arrow keys start.
            self.set_state(0, LVIS_FOCUSED, LVIS_FOCUSED);
        }
        for (at, list) in lists.iter().enumerate() {
            for (column, text) in [(0, list.title.clone()), (1, list.status(now))] {
                let (mut text, mut old) = (wide(text), [0u16; 256]);
                let mut item = LVITEMW { iSubItem: column, ..Default::default() };
                (item.pszText, item.cchTextMax) = (old.as_mut_ptr(), old.len() as i32);
                let length = self.send(LIST, LVM_GETITEMTEXTW, at, (&raw mut item) as isize) as usize;
                if old[..length] != text[..text.len() - 1] {
                    item.pszText = text.as_mut_ptr();
                    self.send(LIST, LVM_SETITEMTEXTW, at, (&raw const item) as isize);
                }
            }
            if self.is_checked(at) != list.is_on {
                self.set_state(at, if list.is_on { 2 << 12 } else { 1 << 12 }, LVIS_STATEIMAGEMASK);
            }
        }
    }

    fn set_state(&self, row: usize, state: u32, mask: u32) {
        let item = LVITEMW { state, stateMask: mask, ..Default::default() };
        self.send(LIST, LVM_SETITEMSTATE, row, (&raw const item) as isize);
    }

    /// The switch is the second of two pictures if it is on.
    fn is_checked(&self, row: usize) -> bool {
        self.send(LIST, LVM_GETITEMSTATE, row, LVIS_STATEIMAGEMASK as isize) >> 12 == 2
    }

    /// The name and title of the selected list, if it is one of the user's own.
    fn selected_own(&self, view: &View) -> Option<(String, String)> {
        let row = self.send(LIST, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
        let list = view.lists.all.get(usize::try_from(row).ok()?)?;
        list.is_own.then(|| (list.name.clone(), list.title.clone()))
    }

    /// None for what is left to Windows.
    unsafe fn hear(&self, app: &App, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let window = self.window.get();
        let look = self.look.borrow().clone()?;
        // SAFETY: as in `procedure`.
        unsafe {
            match message {
                WM_COMMAND if (wparam >> 16) as u32 == BN_CLICKED => self.press(app, wparam & 0xffff),
                WM_NOTIFY => return self.notice(app, &look, lparam),
                WM_CLOSE => {
                    // First, or Windows brings another program's window in front.
                    SetForegroundWindow(app.window.get());
                    ShowWindow(window, SW_HIDE);
                }
                WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
                    let focus = GetFocus();
                    if IsChild(window, focus) != 0 {
                        self.focus.set(focus);
                    }
                }
                WM_SETFOCUS => {
                    let before = self.focus.get();
                    SetFocus(if before.is_null() { self.control(LIST) } else { before });
                }
                // What Enter presses.
                DM_GETDEFID => {
                    let id = match GetDlgCtrlID(GetFocus()) as usize {
                        ADDRESS => ADD,
                        id @ (REMOVE | UPDATE | ADD | ADD_FILE | CLOSE) => id,
                        _ => CLOSE,
                    };
                    return Some((DC_HASDEFID << 16) as LRESULT | id as LRESULT);
                }
                WM_ERASEBKGND => {
                    let mut all = RECT::default();
                    GetClientRect(window, &mut all);
                    FillRect(wparam as HDC, &all, look.background);
                    return Some(1);
                }
                WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
                    let (to, id) = (wparam as HDC, GetDlgCtrlID(lparam as HWND) as usize);
                    SetTextColor(
                        to,
                        match id {
                            PROBLEM => look.trouble(),
                            SUMMARY | ADD_DETAIL => look.quiet(),
                            _ => look.text(),
                        },
                    );
                    if message == WM_CTLCOLOREDIT {
                        SetBkColor(to, look.card_color());
                        return Some(look.card as LRESULT);
                    }
                    SetBkMode(to, TRANSPARENT as i32);
                    return Some(look.background as LRESULT);
                }
                WM_DPICHANGED => {
                    let place = &*(lparam as *const RECT);
                    SetWindowPos(window, null_mut(), place.left, place.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
                    self.dress();
                }
                _ => return None,
            }
        }
        Some(0)
    }

    fn press(&self, app: &App, id: usize) {
        match id {
            // Escape too.
            CLOSE => _ = unsafe { PostMessageW(self.window.get(), WM_CLOSE, 0, 0) },
            UPDATE => app.order(Order::UpdateLists),
            ADD => {
                self.is_adding.set(true);
                app.order(Order::AddList(text_of(self.control(ADDRESS))));
            }
            ADD_FILE => self.ask_for_file(app),
            REMOVE => self.ask_to_remove(app),
            _ => {}
        }
    }

    /// Something happened in the list.
    ///
    /// # Safety
    /// `lparam` must be what came with `WM_NOTIFY`.
    unsafe fn notice(&self, app: &App, look: &Look, lparam: LPARAM) -> Option<LRESULT> {
        // SAFETY: the number says which structure it is.
        unsafe {
            let what = &*(lparam as *const NMHDR);
            if what.idFrom != LIST {
                return None;
            }
            match what.code {
                LVN_ITEMCHANGED if !self.is_filling.get() => {
                    let item = &*(lparam as *const NMLISTVIEW);
                    let view = app.view.borrow().clone();
                    let (new, old) =
                        (item.uNewState & LVIS_STATEIMAGEMASK, item.uOldState & LVIS_STATEIMAGEMASK);
                    if new != old && new != 0 && old != 0 {
                        let list = view.lists.all.get(item.iItem as usize)?;
                        app.order(Order::UseList(list.name.clone(), new >> 12 == 2));
                    }
                    self.enable(REMOVE, self.selected_own(&view).is_some());
                    Some(0)
                }
                LVN_KEYDOWN if (*(lparam as *const NMLVKEYDOWN)).wVKey == VK_DELETE => {
                    self.ask_to_remove(app);
                    Some(0)
                }
                // Windows writes the titles of the two parts in dark blue, on dark too.
                NM_CUSTOMDRAW if look.is_dark => {
                    let draw = &mut *(lparam as *mut NMLVCUSTOMDRAW);
                    if draw.nmcd.dwDrawStage != CDDS_PREPAINT || draw.dwItemType != LVCDI_GROUP {
                        return None;
                    }
                    let title =
                        wide(if draw.nmcd.dwItemSpec == OWN as usize { PARTS[0].1 } else { PARTS[1].1 });
                    SelectObject(draw.nmcd.hdc, look.font(Kind::Strong));
                    SetBkMode(draw.nmcd.hdc, TRANSPARENT as i32);
                    SetTextColor(draw.nmcd.hdc, look.text());
                    draw.rcText.left += look.px(6);
                    let format = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
                    DrawTextW(draw.nmcd.hdc, title.as_ptr(), -1, &mut draw.rcText, format);
                    Some(CDRF_SKIPDEFAULT as LRESULT)
                }
                _ => None,
            }
        }
    }

    fn ask_to_remove(&self, app: &App) {
        let Some((name, title)) = self.selected_own(&app.view.borrow().clone()) else { return };
        let owner = self.window.get();
        if app.dialog(owner, &format!("Remove {title}?"), "", &[(REMOVE, "&Remove")]) == REMOVE as i32 {
            app.order(Order::RemoveList(name));
        }
    }

    fn ask_for_file(&self, app: &App) {
        let mut path = vec![0u16; 32_768];
        let kinds: Vec<u16> =
            "Filter lists (*.txt)\0*.txt\0All files (*.*)\0*.*\0\0".encode_utf16().collect();
        let mut question = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.window.get(),
            lpstrFilter: kinds.as_ptr(),
            lpstrFile: path.as_mut_ptr(),
            nMaxFile: path.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY,
            ..Default::default()
        };
        // SAFETY: what `question` points to outlives the call, and it says how much room there is.
        if unsafe { GetOpenFileNameW(&mut question) } != 0 {
            let length = path.iter().position(|unit| *unit == 0).unwrap_or(path.len());
            app.order(Order::AddListFrom(String::from_utf16_lossy(&path[..length]).into()));
        }
    }
}
