mod ai;
mod ai_worker;
mod app;
mod config;
mod database;
mod db_worker;
mod error;
mod game;
mod game_session;
mod i18n;
mod storage;
mod ui;

rust_i18n::i18n!("locales", fallback = "en");

fn main() -> eframe::Result<()> {
    i18n::apply(i18n::Language::System);
    let startup = app::AppServices::new().map_err(|error| error.to_string());
    let config = startup
        .as_ref()
        .map(|services| services.config.clone())
        .unwrap_or_default();
    // Apply the saved (or system) locale before any UI text is produced.
    i18n::apply(i18n::Language::from_code(
        config.network.language.as_deref(),
    ));
    let title = rust_i18n::t!("app.title").to_string();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("embedded application icon must be a valid PNG");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(&title)
            .with_icon(icon)
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([900.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            // Load system fonts on demand so chess glyphs (♔♙…) render
            // even though the bundled egui fonts only cover Latin+Cyrillic.
            cc.egui_ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
            let app: Box<dyn eframe::App> = match startup {
                Ok(services) => Box::new(ui::ChessApp::new(services)),
                Err(error) => Box::new(ui::StartupErrorApp::new(error)),
            };
            Ok(app)
        }),
    )
}
