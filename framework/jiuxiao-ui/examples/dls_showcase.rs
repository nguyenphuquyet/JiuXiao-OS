//! `cargo run -p jiuxiao-ui --example dls_showcase` writes two PNG files.

use jiuxiao_gfx::Pixmap;
use jiuxiao_ui::controls::{data, harmony::*, layout};
use jiuxiao_ui::themes::{resolve, ThemeMode};
use jiuxiao_ui::tokens::harmony::BRAND;
use jiuxiao_ui::typography::Fonts;
use jiuxiao_ui::window::RectF;

fn main() {
    let f = Fonts::new();
    for (mode, file) in [(ThemeMode::Light, "dls-light.png"), (ThemeMode::Dark, "dls-dark.png")] {
        let p = resolve(mode, false, false, BRAND);
        let mut pm = Pixmap::new(720, 560).expect("pixmap");
        pm.fill(p.panel);
        let r = RectF::new;
        let kinds = [ButtonKind::Emphasized, ButtonKind::Normal, ButtonKind::Text, ButtonKind::Danger];
        for (i, kind) in kinds.into_iter().enumerate() {
            button(&mut pm, &f, &p, r(24.0 + 128.0 * i as f32, 24.0, 112.0, 40.0), "Button", kind, true);
        }
        switch(&mut pm, &p, 24.0, 90.0, true);
        switch(&mut pm, &p, 76.0, 90.0, false);
        checkbox(&mut pm, &p, 140.0, 100.0, true);
        radio(&mut pm, &p, 176.0, 100.0, true);
        slider(&mut pm, &p, r(220.0, 88.0, 220.0, 24.0), 0.6);
        circular_progress(&mut pm, &p, 480.0, 100.0, 14.0, 0.7);
        text_field(&mut pm, &f, &p, r(24.0, 132.0, 320.0, 40.0), "", "Text field", true);
        search_field(&mut pm, &f, &p, r(360.0, 132.0, 320.0, 40.0), "");
        segmented(&mut pm, &f, &p, r(24.0, 192.0, 320.0, 36.0), &["Day", "Week", "Month"], 1);
        layout::tab_bar(&mut pm, &f, &p, r(360.0, 188.0, 320.0, 44.0), &["Home", "Files", "Me"], 0);
        data::list(&mut pm, &f, &p, 24.0, 248.0, 320.0, &[("Wi-Fi", "On"), ("Bluetooth", "Off")]);
        data::statistics_card(&mut pm, &f, &p, r(360.0, 248.0, 150.0, 96.0), "Storage", "64%");
        data::chart(&mut pm, &p, r(530.0, 248.0, 150.0, 96.0), &[3.0, 5.0, 2.0, 6.0]);
        data::calendar(&mut pm, &f, &p, r(24.0, 368.0, 320.0, 176.0), 4, 31, 1);
        pm.save_png(file).expect("save png");
        println!("{file}");
    }
}
