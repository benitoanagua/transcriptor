use eframe::egui;
use egui::{Color32, RichText, Stroke, Vec2};

const BG: Color32 = Color32::from_rgb(15, 18, 24);
const SIDEBAR: Color32 = Color32::from_rgb(19, 23, 30);
const PANEL: Color32 = Color32::from_rgb(25, 30, 39);
const PANEL_SOFT: Color32 = Color32::from_rgb(30, 36, 47);
const BORDER: Color32 = Color32::from_rgb(43, 51, 64);
const TEXT: Color32 = Color32::from_rgb(231, 236, 243);
const MUTED: Color32 = Color32::from_rgb(139, 151, 168);
const ACCENT: Color32 = Color32::from_rgb(65, 145, 235);
const GREEN: Color32 = Color32::from_rgb(62, 190, 133);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Studio,
    Library,
    Transcripts,
    Settings,
    Activity,
}

impl Page {
    const ALL: [(Self, &'static str, &'static str); 5] = [
        (Self::Studio, "◉", "Estudio"),
        (Self::Library, "▤", "Biblioteca"),
        (Self::Transcripts, "≡", "Transcripciones"),
        (Self::Settings, "⚙", "Ajustes"),
        (Self::Activity, "◷", "Registro"),
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Studio => "Estudio",
            Self::Library => "Biblioteca",
            Self::Transcripts => "Transcripciones",
            Self::Settings => "Ajustes",
            Self::Activity => "Registro",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Studio => "Graba micrófono y audio del sistema en pistas independientes.",
            Self::Library => "Encuentra y administra tus sesiones locales.",
            Self::Transcripts => "Consulta transcripciones y trabaja con sus marcas de tiempo.",
            Self::Settings => "Configura dispositivos, almacenamiento y procesamiento local.",
            Self::Activity => "Eventos recientes de la aplicación.",
        }
    }
}

pub struct TranscriptorApp {
    active_page: Page,
    audio_inventory: transcriptor_audio::AudioInventory,
}

impl TranscriptorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);
        Self {
            active_page: Page::Studio,
            audio_inventory: transcriptor_audio::AudioInventory::discover(),
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("main_navigation")
            .exact_size(224.0)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR)
                    .inner_margin(egui::Margin::same(18))
                    .stroke(Stroke::new(1.0, BORDER)),
            )
            .show(ui, |ui| {
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("T")
                                .size(19.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .sense(egui::Sense::hover()),
                    );
                    egui::Frame::new()
                        .fill(ACCENT)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(9, 6))
                        .show(ui, |ui| {
                            ui.label(RichText::new("TRANSCRIPTOR").strong().color(Color32::WHITE));
                        });
                });

                ui.add_space(34.0);
                ui.label(
                    RichText::new("WORKSPACE")
                        .size(10.0)
                        .strong()
                        .color(MUTED),
                );
                ui.add_space(10.0);

                for (page, glyph, label) in Page::ALL {
                    let selected = self.active_page == page;
                    let fill = if selected { PANEL_SOFT } else { SIDEBAR };
                    let text_color = if selected { TEXT } else { MUTED };

                    let response = egui::Frame::new()
                        .fill(fill)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(10, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(glyph).size(15.0).color(if selected { ACCENT } else { MUTED }));
                                ui.label(RichText::new(label).size(13.0).color(text_color).strong());
                            });
                        })
                        .response
                        .interact(egui::Sense::click());

                    if response.clicked() {
                        self.active_page = page;
                    }
                    ui.add_space(4.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    egui::Frame::new()
                        .fill(PANEL)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(10.0)
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new("PROCESAMIENTO LOCAL").size(10.0).strong().color(MUTED));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.colored_label(GREEN, "●");
                                ui.label(RichText::new("Sin conexión requerida").size(11.0).color(TEXT));
                            });
                            ui.add_space(3.0);
                            ui.label(RichText::new("Tus grabaciones permanecen en este equipo.").size(10.0).color(MUTED));
                        });
                    ui.add_space(10.0);
                    ui.label(RichText::new("PREVIEW · 0.1.0").size(10.0).color(MUTED));
                });
            });
    }

    fn top_bar(&self, ui: &mut egui::Ui) {
        egui::Panel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(26, 16))
                    .stroke(Stroke::new(1.0, BORDER)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(self.active_page.title()).size(19.0).strong().color(TEXT));
                        ui.label(RichText::new(self.active_page.subtitle()).size(11.5).color(MUTED));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(PANEL)
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(20.0)
                            .inner_margin(egui::Margin::symmetric(11, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.colored_label(GREEN, "●");
                                    ui.label(RichText::new("LOCAL").size(10.0).strong().color(TEXT));
                                });
                            });
                        ui.add_space(8.0);
                        ui.label(RichText::new("Windows desktop").size(11.0).color(MUTED));
                    });
                });
            });
    }

    fn studio(&self, ui: &mut egui::Ui) {
        let input_status = device_summary(&self.audio_inventory.inputs, self.audio_inventory.input_error.as_deref(), "No se detectaron entradas de audio");
        let output_status = device_summary(&self.audio_inventory.outputs, self.audio_inventory.output_error.as_deref(), "No se detectaron salidas de audio; loopback aún no está implementado");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Nueva grabación").size(16.0).strong().color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("LISTO PARA CONFIGURAR").size(10.0).strong().color(GREEN));
            });
        });
        ui.add_space(14.0);

        ui.columns(2, |columns| {
            device_card(&mut columns[0], "◉", "Micrófono", "Dispositivos de entrada", &input_status);
            device_card(&mut columns[1], "▣", "Audio del sistema", "Salida detectada · loopback pendiente", &output_status);
        });

        ui.add_space(14.0);
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SESIÓN ACTUAL").size(10.0).strong().color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("●  INACTIVA").size(10.0).strong().color(MUTED));
                    });
                });
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("00:00:00").size(42.0).monospace().strong().color(TEXT));
                    ui.add_space(4.0);
                    ui.label(RichText::new("La grabación todavía no ha comenzado").size(12.0).color(MUTED));
                    ui.add_space(22.0);
                    let button = egui::Button::new(
                        RichText::new("  ●   Iniciar grabación").size(13.0).strong().color(Color32::WHITE),
                    )
                    .fill(ACCENT)
                    .corner_radius(9.0)
                    .min_size(Vec2::new(210.0, 42.0));
                    ui.add_enabled(false, button);
                    ui.add_space(10.0);
                    ui.label(RichText::new("La captura se habilitará cuando integremos el motor de audio.").size(10.0).color(MUTED));
                });
                ui.add_space(8.0);
            });

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Sesiones recientes").size(14.0).strong().color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("0 sesiones").size(10.0).color(MUTED));
            });
        });
        ui.add_space(8.0);
        empty_state(ui, "Aún no hay grabaciones", "Tus sesiones aparecerán aquí cuando completes tu primera captura.");
    }

    fn placeholder_page(&self, ui: &mut egui::Ui) {
        let (title, description) = match self.active_page {
            Page::Library => ("Tu biblioteca está preparada", "Aquí aparecerán las sesiones locales, sus pistas y sus metadatos."),
            Page::Transcripts => ("Tus transcripciones aparecerán aquí", "Podrás consultar texto, marcas de tiempo y exportaciones."),
            Page::Settings => ("Configuración de Transcriptor", "La configuración de audio, Whisper, privacidad y almacenamiento se incorporará en las siguientes fases."),
            Page::Activity => ("Sin actividad todavía", "Los eventos de captura, transcripción y mantenimiento aparecerán en este registro."),
            Page::Studio => unreachable!(),
        };
        ui.add_space(12.0);
        empty_state(ui, title, description);
    }
}

impl eframe::App for TranscriptorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.sidebar(ui);
        self.top_bar(ui);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(26)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(1100.0);
                        match self.active_page {
                            Page::Studio => self.studio(ui),
                            _ => self.placeholder_page(ui),
                        }
                    });
            });
    }
}

fn device_summary(devices: &[transcriptor_audio::AudioDevice], error: Option<&str>, empty: &str) -> String {
    if let Some(error) = error {
        return format!("No se pudo consultar: {error}");
    }
    match devices.first() {
        Some(device) => {
            let default = if device.is_default { " (predeterminado)" } else { "" };
            if devices.len() > 1 {
                format!("{}{} · y {} más", device.name, default, devices.len() - 1)
            } else {
                format!("{}{}", device.name, default)
            }
        }
        None => empty.to_owned(),
    }
}

fn device_card(ui: &mut egui::Ui, glyph: &str, title: &str, kind: &str, status: &str) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(12.0)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(glyph).size(19.0).color(ACCENT));
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(13.0).strong().color(TEXT));
                    ui.label(RichText::new(kind).size(10.0).color(MUTED));
                });
            });
            ui.add_space(14.0);
            ui.label(RichText::new(status).size(11.0).color(MUTED));
            ui.add_space(8.0);
            ui.add(
                egui::ProgressBar::new(0.0)
                    .desired_height(5.0)
                    .fill(ACCENT)
                    .text("Sin señal"),
            );
        });
}

fn empty_state(ui: &mut egui::Ui, title: &str, description: &str) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(24))
        .show(ui, |ui| {
            ui.set_min_height(104.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("◌").size(24.0).color(MUTED));
                ui.add_space(5.0);
                ui.label(RichText::new(title).size(13.0).strong().color(TEXT));
                ui.label(RichText::new(description).size(11.0).color(MUTED));
            });
        });
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = SIDEBAR;
    visuals.faint_bg_color = PANEL_SOFT;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = ACCENT;
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.bg_fill = PANEL_SOFT;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(39, 49, 64);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.window_corner_radius = egui::CornerRadius::same(12);
    ctx.set_visuals(visuals);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = Vec2::new(10.0, 9.0);
        style.spacing.button_padding = Vec2::new(10.0, 7.0);
        style.animation_time = 0.12;
    });
}
