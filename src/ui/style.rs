use std::fmt::Write;
use x3::{config::Accent, protocol::DPI_SLOTS};

pub const COLORS: [(Accent, &str, u32); 6] = [
    (Accent::Purple, "Purple", 0xb18aff),
    (Accent::Cyan, "Electric cyan", 0x48dfff),
    (Accent::Coral, "Coral red", 0xff716f),
    (Accent::Emerald, "Emerald", 0x44e5aa),
    (Accent::Amber, "Amber", 0xffbc52),
    (Accent::Ice, "Ice white", 0xe5f2ff),
];
/// Stage color choices: the stage defaults, then a few extra hues.
pub const PALETTE: [u32; 12] = [
    0x5385ff, 0x30e5ff, 0x53ea82, 0xffe95a, 0xff515e, 0xc666ff, 0xffa538, 0xffffff, 0xff6bd6,
    0x7c6bff, 0xb6ff4d, 0x4dffd2,
];

pub fn rgb(value: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((value >> shift) & 255u32) as f32 / 255.)
}

pub fn install() -> gtk::CssProvider {
    let provider = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    provider
}

pub fn paint(provider: &gtk::CssProvider, accent: u32, stages: &[u32; DPI_SLOTS]) {
    let mut css = include_str!("studio.css").replace("ACCENT", &format!("#{accent:06x}"));
    for (i, (_, _, hex)) in COLORS.iter().enumerate() {
        writeln!(css, ".swatch.s{i} {{background: #{hex:06x};}}").unwrap();
    }
    for (i, hex) in PALETTE.iter().enumerate() {
        writeln!(css, ".pick.p{i} {{background: #{hex:06x};}}").unwrap();
    }
    for (i, hex) in stages.iter().enumerate() {
        writeln!(
            css,
            ".stage.s{i} .dot {{background: #{hex:06x};}} \
             .stage.s{i}.selected {{background: alpha(#{hex:06x},.07); box-shadow: inset 2px 0 #{hex:06x};}} \
             .stage.s{i}.selected .index {{color: #{hex:06x};}}"
        )
        .unwrap();
    }
    provider.load_from_data(&css);
}
