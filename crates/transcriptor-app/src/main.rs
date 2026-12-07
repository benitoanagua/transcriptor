use transcriptor_ui::TranscriptorApp;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 640.0])
            .with_title("Transcriptor"),
        ..Default::default()
    };

    eframe::run_native(
        "Transcriptor",
        options,
        Box::new(|creation_context| {
            Ok(Box::new(TranscriptorApp::new(creation_context)))
        }),
    )
}
