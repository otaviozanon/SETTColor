use crate::branding;
use crate::i18n::Strings;
use tray_icon::menu::{Menu, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub struct Tray {
    pub _icon: TrayIcon,
    pub show: MenuItem,
    pub boost: MenuItem,
    pub autostart: MenuItem,
    pub quit: MenuItem,
}

pub fn create(strings: &Strings) -> Option<Tray> {
    let menu = Menu::new();
    let show = MenuItem::new(strings.show, true, None);
    let boost = MenuItem::new(strings.boost_on, true, None);
    let autostart = MenuItem::new(strings.autostart, true, None);
    let quit = MenuItem::new(strings.quit, true, None);
    menu.append(&show).ok()?;
    menu.append(&boost).ok()?;
    menu.append(&autostart).ok()?;
    menu.append(&quit).ok()?;

    let icon = Icon::from_rgba(branding::icon_rgba(32), 32, 32).ok()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("SETTColor")
        .with_icon(icon)
        .build()
        .ok()?;
    Some(Tray {
        _icon: tray,
        show,
        boost,
        autostart,
        quit,
    })
}
