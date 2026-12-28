//! The window with the filter lists: a switch for each, and the user's own to add and remove. It
//! writes `lists.json`, which the blocker reads, and tells the blocker to.

use crate::{
    choices::{self, Choices, Own},
    view::List,
    window::now,
};
use ad150::desk::{self, Ask};
use adw::prelude::*;
use gtk::glib;
use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

struct Lists {
    dir: PathBuf,
    window: adw::PreferencesWindow,
    own: adw::PreferencesGroup,
    own_rows: RefCell<Vec<adw::ActionRow>>,
    /// Every list's row, by the list's name, to say how old its copy is.
    rows: RefCell<Vec<(String, adw::ActionRow)>>,
    /// The window to pick a file in, while it is open.
    chooser: RefCell<Option<gtk::FileChooserNative>>,
    is_closed: Cell<bool>,
}

pub fn open(parent: &adw::ApplicationWindow, dir: &Path) {
    let address = adw::EntryRow::builder().title("Web address of a list").show_apply_button(true).build();
    let file = adw::ActionRow::builder().title("Add From a File…").activatable(true).build();
    file.add_suffix(&gtk::Image::from_icon_name("document-open-symbolic"));
    let adding = adw::PreferencesGroup::builder()
        .title("Add a List")
        .description("In the format of EasyList and uBlock Origin. A list from a file is copied.")
        .build();
    adding.add(&address);
    adding.add(&file);
    let own = adw::PreferencesGroup::builder().title("Your Lists").build();
    let included = adw::PreferencesGroup::builder().title("Lists That Come With ad150").build();
    let page = adw::PreferencesPage::new();
    for group in [&adding, &own, &included] {
        page.add(group);
    }
    let window = adw::PreferencesWindow::builder()
        .transient_for(parent)
        .modal(true)
        .title("Filter Lists")
        .search_enabled(false)
        .default_width(520)
        .default_height(680)
        .build();
    window.add(&page);

    let this = Rc::new(Lists {
        dir: dir.to_owned(),
        window,
        own,
        own_rows: RefCell::default(),
        rows: RefCell::default(),
        chooser: RefCell::default(),
        is_closed: Cell::new(false),
    });
    let choices = this.read().unwrap_or_default();
    for list in List::all(dir, &choices).into_iter().filter(|list| !list.is_own) {
        included.add(&this.row(&list));
    }
    this.show_own(&choices);

    let it = this.clone();
    address.connect_apply(move |address| match Own::typed(&address.text()) {
        Some(list) => {
            address.set_text("");
            it.add(list);
        }
        None => it.say("That is not a web address"),
    });
    let it = this.clone();
    file.connect_activated(move |_| it.clone().pick_file());
    let it = this.clone();
    this.window.connect_close_request(move |_| {
        it.is_closed.set(true);
        glib::Propagation::Proceed
    });
    let it = this.clone();
    glib::timeout_add_seconds_local(2, move || {
        if it.is_closed.get() {
            // The rows keep this, and this the rows.
            it.rows.borrow_mut().clear();
            it.own_rows.borrow_mut().clear();
            return glib::ControlFlow::Break;
        }
        it.show_ages();
        glib::ControlFlow::Continue
    });
    this.window.present();
}

impl Lists {
    fn say(&self, what: &str) {
        self.window.add_toast(adw::Toast::new(what));
    }

    /// None, after saying so, if the file makes no sense: writing would lose what is in it.
    fn read(&self) -> Option<Choices> {
        let choices = Choices::read(&self.dir);
        if choices.is_err() {
            self.say("lists.json in ad150’s folder cannot be read, so nothing was changed");
        }
        choices.ok()
    }

    /// Makes a change to the user's choices, and has the blocker go by them. Returns them.
    fn change(&self, change: impl FnOnce(&mut Choices)) -> Option<Choices> {
        let mut choices = self.read()?;
        change(&mut choices);
        if let Err(why) = fs::create_dir_all(&self.dir).and_then(|()| choices.write(&self.dir)) {
            self.say(&format!("Couldn’t save that: {why}"));
            return None;
        }
        // If the blocker is not running, it reads the file when it starts.
        let _ = desk::ask(&self.dir, Ask::ChooseLists);
        Some(choices)
    }

    /// A list's row, with its switch.
    fn row(self: &Rc<Self>, list: &List) -> adw::ActionRow {
        let switch = gtk::Switch::builder().valign(gtk::Align::Center).active(list.is_on).build();
        let row = adw::ActionRow::builder()
            .title(&list.title)
            .use_markup(false)
            .subtitle(list.status(now()))
            .activatable_widget(&switch)
            .build();
        row.add_suffix(&switch);
        let (it, name) = (self.clone(), list.name.clone());
        switch.connect_active_notify(move |switch| {
            let is_on = switch.is_active();
            it.change(|choices| match is_on {
                true => drop(choices.off.remove(&name)),
                false => drop(choices.off.insert(name.clone())),
            });
            it.show_ages();
        });
        self.rows.borrow_mut().push((list.name.clone(), row.clone()));
        row
    }

    fn show_own(self: &Rc<Self>, choices: &Choices) {
        for row in self.own_rows.borrow_mut().drain(..) {
            self.own.remove(&row);
        }
        self.rows.borrow_mut().retain(|(name, _)| !name.starts_with("own-"));
        for list in List::all(&self.dir, choices).into_iter().filter(|list| list.is_own) {
            let row = self.row(&list);
            let remove = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text(format!("Remove {}", list.title))
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            row.add_suffix(&remove);
            let it = self.clone();
            remove.connect_clicked(move |_| it.remove(&list.name));
            self.own.add(&row);
            self.own_rows.borrow_mut().push(row);
        }
        self.own.set_visible(!self.own_rows.borrow().is_empty());
    }

    fn show_ages(&self) {
        let Ok(choices) = Choices::read(&self.dir) else { return };
        let lists = List::all(&self.dir, &choices);
        for (name, row) in self.rows.borrow().iter() {
            if let Some(list) = lists.iter().find(|list| list.name == *name) {
                row.set_subtitle(&list.status(now()));
            }
        }
    }

    fn add(self: &Rc<Self>, list: Own) {
        let mut is_new = true;
        let choices = self.change(|choices| {
            let is_same = |own: &Own| own.address.is_some() && own.address == list.address;
            is_new = !choices.own.iter().any(is_same);
            if is_new {
                choices.own.push(list);
            }
        });
        if !is_new {
            self.say("That list is here already");
        }
        if let Some(choices) = choices {
            self.show_own(&choices);
        }
    }

    fn remove(self: &Rc<Self>, name: &str) {
        let choices = self.change(|choices| {
            choices.own.retain(|own| own.id != name);
            choices.off.remove(name);
        });
        if let Some(choices) = choices {
            // Its copy too. The blocker no longer knows of it.
            let _ = fs::remove_file(choices::copy_of(&self.dir, name));
            self.show_own(&choices);
        }
    }

    // GTK 4.10 has a newer way, which Debian 12 lacks.
    #[allow(deprecated)]
    fn pick_file(self: Rc<Self>) {
        let chooser = gtk::FileChooserNative::new(
            Some("Add a Filter List"),
            Some(&self.window),
            gtk::FileChooserAction::Open,
            Some("Add"),
            Some("Cancel"),
        );
        chooser.set_modal(true);
        let it = self.clone();
        chooser.connect_response(move |chooser, response| {
            let file = chooser.file().and_then(|file| file.path());
            it.chooser.take();
            let Some(file) = file.filter(|_| response == gtk::ResponseType::Accept) else { return };
            match Own::from_file(&it.dir, &file) {
                Ok(Some(list)) => it.add(list),
                Ok(None) => it.say("That file is not a filter list"),
                Err(why) => it.say(&format!("Couldn’t read that file: {why}")),
            }
        });
        chooser.show();
        // Nothing else keeps it.
        *self.chooser.borrow_mut() = Some(chooser);
    }
}
