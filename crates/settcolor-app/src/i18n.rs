use settcolor_core::config::Language;

pub struct Strings {
    pub app_title: &'static str,
    pub general: &'static str,
    pub desktop: &'static str,
    pub profiles: &'static str,
    pub add_app: &'static str,
    pub processes: &'static str,
    pub boost_on: &'static str,
    pub boost_off: &'static str,
    pub resolution_switch: &'static str,
    pub remove: &'static str,
    pub cancel: &'static str,
    pub default_value: &'static str,
    pub settings: &'static str,
    pub autostart: &'static str,
    pub language: &'static str,
    pub auto: &'static str,
    pub import: &'static str,
    pub warnings: &'static str,
    pub no_gpu: &'static str,
    pub copy_diagnostics: &'static str,
    pub quit: &'static str,
    pub show: &'static str,
    pub hotkey_failed: &'static str,
    pub name: &'static str,
    pub primary_monitor_only: &'static str,
    pub never_change_resolution: &'static str,
    pub gpu: &'static str,
    pub restart_to_apply: &'static str,
    pub select_process: &'static str,
    pub add: &'static str,
    pub refresh: &'static str,
    pub filter: &'static str,
    pub import_title: &'static str,
    pub import_desc: &'static str,
    pub import_confirm: &'static str,
    pub loading: &'static str,
    pub saturation: &'static str,
    pub brightness: &'static str,
    pub contrast: &'static str,
    pub hue: &'static str,
    pub monitor: &'static str,
}

static PT: Strings = Strings {
    app_title: "SETTColor",
    general: "Geral",
    desktop: "Desktop",
    profiles: "Perfis",
    add_app: "Adicionar app",
    processes: "Processos",
    boost_on: "Boost: ON",
    boost_off: "Boost: OFF",
    resolution_switch: "Mudar resolução ao focar",
    remove: "Remover",
    cancel: "Cancelar",
    default_value: "Padrão",
    settings: "Configurações",
    autostart: "Iniciar com o Windows",
    language: "Idioma",
    auto: "Automático",
    import: "Importar vibranceGUI",
    warnings: "Avisos",
    no_gpu: "Nenhuma GPU compatível encontrada.",
    copy_diagnostics: "Copiar diagnóstico",
    quit: "Sair",
    show: "Mostrar",
    hotkey_failed: "Hotkey Ctrl+Alt+V indisponível",
    name: "Nome",
    primary_monitor_only: "Só no monitor principal",
    never_change_resolution: "Nunca trocar resolução",
    gpu: "GPU",
    restart_to_apply: "Reinicie o app para aplicar.",
    select_process: "Selecionar processo",
    add: "Adicionar",
    refresh: "Atualizar",
    filter: "Filtrar",
    import_title: "Importar vibranceGUI",
    import_desc: "Configuração antiga encontrada. Os valores serão convertidos para a escala do driver atual.",
    import_confirm: "Importar",
    loading: "Carregando…",
    saturation: "Saturação",
    brightness: "Brilho",
    contrast: "Contraste",
    hue: "Matiz",
    monitor: "Monitor",
};

static EN: Strings = Strings {
    app_title: "SETTColor",
    general: "General",
    desktop: "Desktop",
    profiles: "Profiles",
    add_app: "Add app",
    processes: "Processes",
    boost_on: "Boost: ON",
    boost_off: "Boost: OFF",
    resolution_switch: "Switch resolution on focus",
    remove: "Remove",
    cancel: "Cancel",
    default_value: "Default",
    settings: "Settings",
    autostart: "Start with Windows",
    language: "Language",
    auto: "Automatic",
    import: "Import vibranceGUI",
    warnings: "Warnings",
    no_gpu: "No compatible GPU found.",
    copy_diagnostics: "Copy diagnostics",
    quit: "Quit",
    show: "Show",
    hotkey_failed: "Hotkey Ctrl+Alt+V unavailable",
    name: "Name",
    primary_monitor_only: "Primary monitor only",
    never_change_resolution: "Never change resolution",
    gpu: "GPU",
    restart_to_apply: "Restart the app to apply.",
    select_process: "Select process",
    add: "Add",
    refresh: "Refresh",
    filter: "Filter",
    import_title: "Import vibranceGUI",
    import_desc: "Legacy configuration found. Values will be converted to the current driver scale.",
    import_confirm: "Import",
    loading: "Loading…",
    saturation: "Saturation",
    brightness: "Brightness",
    contrast: "Contrast",
    hue: "Hue",
    monitor: "Monitor",
};

pub fn resolve(language: Language) -> &'static Strings {
    match resolve_language(language) {
        Language::PtBr => &PT,
        _ => &EN,
    }
}

pub fn resolve_language(language: Language) -> Language {
    match language {
        Language::Auto => {
            let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
            if lang & 0x3ff == 0x16 {
                Language::PtBr
            } else {
                Language::En
            }
        }
        other => other,
    }
}

pub fn attr_name(strings: &Strings, attr: settcolor_core::model::Attr) -> &'static str {
    use settcolor_core::model::Attr;
    match attr {
        Attr::Saturation => strings.saturation,
        Attr::Brightness => strings.brightness,
        Attr::Contrast => strings.contrast,
        Attr::Hue => strings.hue,
    }
}
