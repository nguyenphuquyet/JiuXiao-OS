//! Software preview of General > Keyboard with a populated macro table.
//!
//! Usage: cargo run -p jiuxiao-ui --example settings_keyboard_preview -- out.png
//! This is a design preview, not a screenshot of the live Settings client.

use jiuxiao_core::ime::{
    ImeConfig, ImeInputMethod, ImeMacro, ImeShortcut, ImeToneStyle,
};
use jiuxiao_ui::{
    components::settings::{
        render, ImeField, ImeMacroEditor, SettingsModel, SettingsPage, SubPage,
    },
    typography::Fonts,
};

fn main() {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "settings-keyboard-preview.png".to_string());
    let mut model = SettingsModel {
        page: SettingsPage::General,
        sub: Some(SubPage::Keyboard),
        ..SettingsModel::default()
    };
    model.system.user_name = "User".into();
    model.ime = ImeConfig {
        enabled: true,
        input_method: ImeInputMethod::Telex,
        tone_style: ImeToneStyle::Modern,
        auto_restore_english: true,
        shortcut: ImeShortcut::CtrlSpace,
        shortcuts_enabled: true,
        macro_table: vec![ImeMacro {
            from: "vn".into(),
            to: "Việt Nam".into(),
        }],
    };
    model.ime_editor = Some(ImeMacroEditor {
        from: "vn".into(),
        to: "Việt Nam".into(),
        index: Some(0),
    });
    model.ime_focus = ImeField::Test;
    model.ime_test = "Tiếng Việt".into();
    let frame = render(&model, 980, 1120, &Fonts::new()).expect("render Settings");
    frame.pixmap.save_png(&output).expect("write PNG");
    println!(
        "wrote {output} ({}x{}, {} hit regions)",
        frame.pixmap.width(),
        frame.pixmap.height(),
        frame.hits.len()
    );
}
