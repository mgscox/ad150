//! The window itself. It asks the blocker how it is doing every two seconds, and shows that.

use crate::{
    choices::Choices,
    lists,
    service::Service,
    view::{self, List, View},
};
use ad150::desk::{self, Ask};
use adw::prelude::*;
use gtk::{gio, glib};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Also the name of its icon, and of the file that puts it among the desktop's apps.
const ID: &str = "app.ad150.App";

/// As app.sh and host.sh have it: the same place whatever the desktop's settings say.
fn data_dir() -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share/ad150");
    std::env::var_os("AD150_DIR").map_or_else(home, PathBuf::from)
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs())
}

struct Window {
    dir: PathBuf,
    service: Service,
    /// The supported browsers on this computer.
    installed: Vec<String>,
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    title: gtk::Label,
    detail: gtk::Label,
    switch: gtk::Switch,
    blocked: adw::ActionRow,
    banners: adw::ActionRow,
    browsers: adw::PreferencesGroup,
    browser_rows: RefCell<Vec<adw::ActionRow>>,
    lists: adw::ActionRow,
    update: gtk::Button,
    /// The switch is being set to what is so, not by the user.
    is_showing: Cell<bool>,
    /// When the user last turned it on.
    started: Cell<Option<Instant>>,
    /// When the user last turned it off.
    stopped: Cell<Option<Instant>>,
    /// When the user last asked for newer lists.
    asked_for_lists: Cell<Option<Instant>>,
    shown: RefCell<Option<View>>,
}

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(ID).build();
    app.connect_activate(|app| match app.active_window() {
        // Started a second time.
        Some(window) => window.present(),
        None => Window::open(app),
    });
    app.run()
}

fn row(title: &str) -> adw::ActionRow {
    adw::ActionRow::builder().title(title).use_markup(false).build()
}

impl Window {
    fn open(app: &adw::Application) {
        let title = gtk::Label::builder().css_classes(["title-1"]).wrap(true).build();
        let detail = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).build();
        let top = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        top.append(&gtk::Image::builder().icon_name(ID).pixel_size(96).build());
        top.append(&title);
        top.append(&detail);

        let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
        let on = row("Block ads and trackers");
        on.add_suffix(&switch);
        on.set_activatable_widget(Some(&switch));
        let power = adw::PreferencesGroup::new();
        power.add(&on);

        let (blocked, banners) = (row("Ads and trackers blocked"), row("Cookie banners refused"));
        let counts = adw::PreferencesGroup::new();
        counts.add(&blocked);
        counts.add(&banners);

        let browsers = adw::PreferencesGroup::builder().title("Browsers").build();
        let add = gtk::Button::builder().label("Add Extension…").css_classes(["flat"]).build();
        browsers.set_header_suffix(Some(&add));

        let lists = row("Filter lists");
        let update = gtk::Button::builder().label("Update Now").valign(gtk::Align::Center).build();
        lists.add_suffix(&update);
        let choose = row("Choose Lists…");
        choose.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        choose.set_activatable(true);
        let filters = adw::PreferencesGroup::new();
        filters.add(&lists);
        filters.add(&choose);

        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(24).build();
        for margin in ["margin-top", "margin-bottom", "margin-start", "margin-end"] {
            page.set_property(margin, 24);
        }
        page.append(&top);
        for group in [&power, &counts, &browsers, &filters] {
            page.append(group);
        }
        let clamp = adw::Clamp::builder().maximum_size(520).child(&page).build();
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&clamp)
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&scrolled));

        let menu = gio::Menu::new();
        menu.append(Some("Filter Lists…"), Some("win.lists"));
        menu.append(Some("About ad150"), Some("win.about"));
        let menu = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .tooltip_text("Main Menu")
            .primary(true)
            .build();
        let header = adw::HeaderBar::new();
        header.pack_end(&menu);
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        content.append(&header);
        content.append(&toasts);
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("ad150")
            .icon_name(ID)
            .default_width(480)
            .default_height(720)
            .content(&content)
            .build();

        let is_there = |path: &std::path::Path| path.is_file();
        let installed = view::installed(include_str!("../../../app/data/browsers.json"), is_there);
        let this = Rc::new(Self {
            dir: data_dir(),
            service: Service::find(),
            installed,
            window,
            toasts,
            title,
            detail,
            switch,
            blocked,
            banners,
            browsers,
            browser_rows: RefCell::default(),
            lists,
            update,
            is_showing: Cell::new(false),
            started: Cell::new(None),
            stopped: Cell::new(None),
            asked_for_lists: Cell::new(None),
            shown: RefCell::default(),
        });

        // The closures below keep the window's parts, and the window keeps them: it lasts until the
        // program ends, which is when the window is closed.
        let it = this.clone();
        this.switch.connect_active_notify(move |switch| it.turn(switch.is_active()));
        let it = this.clone();
        this.update.connect_clicked(move |_| it.update_lists());
        let it = this.clone();
        add.connect_clicked(move |_| it.explain_extension());
        let it = this.clone();
        choose.connect_activated(move |_| lists::open(&it.window, &it.dir));
        let it = this.clone();
        let lists = gio::ActionEntry::builder("lists")
            .activate(move |window: &adw::ApplicationWindow, _, _| lists::open(window, &it.dir))
            .build();
        let it = this.clone();
        let about = gio::ActionEntry::builder("about").activate(move |_, _, _| it.about()).build();
        this.window.add_action_entries([lists, about]);

        this.refresh();
        let it = this.clone();
        glib::timeout_add_seconds_local(2, move || {
            it.refresh();
            glib::ControlFlow::Continue
        });
        this.window.present();
    }

    fn say(&self, what: &str) {
        self.toasts.add_toast(adw::Toast::new(what));
    }

    fn within(since: &Cell<Option<Instant>>, seconds: u64) -> bool {
        since.get().is_some_and(|since| since.elapsed() < Duration::from_secs(seconds))
    }

    fn refresh(&self) {
        // Just told to stop, it may still answer.
        let is_stopping = Self::within(&self.stopped, 3);
        let status = desk::ask(&self.dir, Ask::Status).ok().filter(|_| !is_stopping);
        // Only asked of systemd when the blocker does not answer.
        let is_starting = status.is_none()
            && !is_stopping
            && (Self::within(&self.started, self.service.patience()) || self.service.is_starting());
        let lists = List::all(&self.dir, &Choices::read(&self.dir).unwrap_or_default());
        let kept = if status.is_none() { desk::counted(&self.dir) } else { serde_json::Value::Null };
        let mut view = View::new(status.as_ref(), &kept, is_starting, &self.installed, lists);
        view.are_updating = Self::within(&self.asked_for_lists, 10);
        self.show(view);
    }

    fn show(&self, view: View) {
        self.lists.set_subtitle(&view.list_summary(now()));
        if self.shown.borrow().as_ref() == Some(&view) {
            return;
        }
        self.title.set_label(view.title());
        self.detail.set_label(&view.detail());
        self.is_showing.set(true);
        self.switch.set_active(view.is_on());
        self.is_showing.set(false);
        self.blocked.set_subtitle(&view.blocked.summary());
        self.banners.set_subtitle(&view.banners.summary());
        self.banners.set_visible(view.banners.week > 0);
        self.update.set_sensitive(view.state == view::State::Blocking && !view.are_updating);

        let mut rows = self.browser_rows.borrow_mut();
        for row in rows.drain(..) {
            self.browsers.remove(&row);
        }
        for browser in &view.browsers {
            let row = row(&browser.name);
            row.set_subtitle(view.browser_status(browser));
            rows.push(row);
        }
        if view.browsers.is_empty() {
            let none = row("No browser that ad150 works with");
            none.set_subtitle(
                "It needs Chrome, Edge, Chromium or Firefox, installed as a normal package and not from Snap or Flatpak.",
            );
            rows.push(none);
        }
        for row in rows.iter() {
            self.browsers.add(row);
        }
        *self.shown.borrow_mut() = Some(view);
    }

    /// The user moved the switch.
    fn turn(&self, on: bool) {
        if self.is_showing.get() {
            return;
        }
        let done = match on {
            true => {
                self.started.set(Some(Instant::now()));
                self.stopped.set(None);
                self.service.start()
            }
            false => {
                self.started.set(None);
                self.stopped.set(Some(Instant::now()));
                self.service.stop(&self.dir)
            }
        };
        if let Err(why) = done {
            self.started.set(None);
            self.stopped.set(None);
            self.say(&format!("That didn’t work: {why}"));
        }
        self.refresh();
    }

    fn update_lists(&self) {
        match desk::ask(&self.dir, Ask::UpdateLists) {
            Ok(_) => self.asked_for_lists.set(Some(Instant::now())),
            Err(why) => self.say(&format!("Couldn’t update: {why}")),
        }
        self.refresh();
    }

    /// The extension is not in the Web Store, so the user has to add it by hand.
    fn explain_extension(&self) {
        let folder = self.service.extension().display().to_string();
        let (firefox, is_signed) = self.service.firefox_extension();
        let firefox = firefox.display().to_string();
        let has_firefox = self.installed.iter().any(|name| name == "Firefox");
        let mut steps = format!(
            "In Chrome, Edge and Chromium:\n\
             1. Close the browser if it is open, and open it again.\n\
             2. Go to chrome://extensions, or edge://extensions in Edge.\n\
             3. Turn on “Developer mode”, and leave it on.\n\
             4. Press “Load unpacked”. In the window that opens, press Ctrl+L and paste this folder:\n\n\
             {folder}\n\n\
             Then press the button “Open” or “Select”, not Enter, which may just close the window."
        );
        if has_firefox && is_signed {
            steps += &format!(
                "\n\nIn Firefox, and again after each newer version of ad150, as Firefox keeps the one it has:\n\
                 1. Press Ctrl+O. In the window that opens, press Ctrl+L and paste this file:\n\n\
                 {firefox}\n\n\
                 Then press the button “Open”.\n\
                 2. Press “Add” when Firefox asks."
            );
        } else if has_firefox {
            steps += &format!(
                "\n\nIn Firefox, each time it is opened, as it forgets the extension when it closes:\n\
                 1. Go to about:debugging, and press “This Firefox”.\n\
                 2. Press “Load Temporary Add-on”. In the window that opens, press Ctrl+L and paste \
                 this file:\n\n\
                 {firefox}\n\n\
                 Then press the button “Open” or “Select”."
            );
        }
        let steps = gtk::Label::builder().label(steps).wrap(true).xalign(0.0).selectable(true).build();
        let dialog = adw::MessageDialog::new(
            Some(&self.window),
            Some("Add the Extension"),
            Some("It is not in a store, so it has to be added by hand, in each browser."),
        );
        dialog.set_extra_child(Some(&steps));
        dialog.add_responses(&[("close", "Close"), ("copy", "Copy Folder")]);
        if has_firefox {
            dialog.add_response("firefox", "Copy File for Firefox");
        }
        dialog.set_response_appearance("copy", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("copy"));
        dialog.set_close_response("close");
        let toasts = self.toasts.clone();
        dialog.connect_response(None, move |dialog, response| {
            let (text, said) = match response {
                "copy" => (&folder, "Copied the folder of the extension"),
                "firefox" => (&firefox, "Copied the file of the extension for Firefox"),
                _ => return,
            };
            dialog.clipboard().set_text(text);
            toasts.add_toast(adw::Toast::new(said));
        });
        dialog.present();
    }

    fn about(&self) {
        let version = self.shown.borrow().as_ref().and_then(|view| view.version.clone());
        let about = adw::AboutWindow::builder()
            .transient_for(&self.window)
            .modal(true)
            .application_name("ad150")
            .application_icon(ID)
            .version(version.unwrap_or_else(|| desk::VERSION.to_owned()))
            .comments("Blocks ads and trackers in Chrome, Edge, Chromium and Firefox.")
            .website("https://ad150.app")
            .issue_url("https://github.com/mgscox/ad150/issues")
            .license_type(gtk::License::Custom)
            .license(
                "ad150’s own code is under the MIT licence. With uBlock Origin’s scripts, it is as a whole \
                 under the GPLv3. The licences of everything else in it are in Licences.txt and \
                 Licences-Rust.html, beside the program.",
            )
            .build();
        about.present();
    }
}
