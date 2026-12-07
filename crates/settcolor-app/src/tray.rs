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

    let icon = Icon::from_rgba(icon_rgba(), 32, 32).ok()?;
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

pub fn icon_rgba() -> Vec<u8> {
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let dx = x as i32 - 16;
            let dy = y as i32 - 16;
            let inside = dx * dx + dy * dy <= 15 * 15;
            let i = (y * 32 + x) * 4;
            if inside {
                rgba[i] = 59;
                rgba[i + 1] = 130;
                rgba[i + 2] = 246;
                rgba[i + 3] = 255;
                if (8..24).contains(&x) && (8..24).contains(&y) && (x + y) % 6 < 3 {
                    rgba[i] = 255;
                    rgba[i + 1] = 255;
                    rgba[i + 2] = 255;
                }
            }
        }
    }
    rgba
}
