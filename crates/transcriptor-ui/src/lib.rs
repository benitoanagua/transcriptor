use eframe::egui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Studio,
    Library,
    Transcripts,
    Settings,
    Activity,
}

impl Page {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Studio, "Estudio"),
        (Self::Library, "Biblioteca"),
        (Self::Transcripts, "Transcripciones"),
        (Self::Settings, "Ajustes"),
        (Self::Activity, "Registro"),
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

    fn description(self) -> &'static str {
        match self {
            Self::Studio => "Graba el micrófono y el audio del sistema en pistas independientes.",
            Self::Library => "Sesiones almacenadas localmente.",
            Self::Transcripts => "Transcripciones y marcas de tiempo.",
            Self::Settings => "Configuración de dispositivos y procesamiento local.",
            Self::Activity => "Eventos recientes de la aplicación.",
        }
    }
}

pub struct TranscriptorApp {
    active_page: Page,
    audio_inventory: transcriptor_audio::AudioInventory,
}

impl TranscriptorApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            active_page: Page::Studio,
            audio_inventory: transcriptor_audio::AudioInventory::discover(),
        }
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("navigation").show(ui, |ui| {
            ui.heading("Transcriptor");
            ui.separator();

            for (page, label) in Page::ALL {
                ui.selectable_value(&mut self.active_page, page, label);
            }

            ui.separator();
            ui.label("Aplicación local");
            ui.label("Las grabaciones permanecen en este equipo.");
        });
    }

    fn header(&self, ui: &mut egui::Ui) {
        egui::Panel::top("page_header").show(ui, |ui| {
            ui.heading(self.active_page.title());
            ui.label(self.active_page.description());
            ui.separator();
        });
    }

    fn studio(&self, ui: &mut egui::Ui) {
        let input_status = device_summary(
            &self.audio_inventory.inputs,
            self.audio_inventory.input_error.as_deref(),
            "No se detectaron entradas de audio",
        );
        let output_status = device_summary(
            &self.audio_inventory.outputs,
            self.audio_inventory.output_error.as_deref(),
            "No se detectaron salidas de audio",
        );

        ui.heading("Dispositivos");
        ui.columns(2, |columns| {
            columns[0].group(|ui| {
                ui.heading("Micrófono");
                ui.label("Dispositivos de entrada");
                ui.label(input_status);
            });

            columns[1].group(|ui| {
                ui.heading("Audio del sistema");
                ui.label("Salida detectada; loopback WASAPI disponible en Windows");
                ui.label(output_status);
            });
        });

        ui.separator();
        ui.heading("Sesión actual");
        ui.label("Estado: inactiva");
        ui.monospace("00:00:00");
        ui.add_enabled(false, egui::Button::new("Iniciar grabación"));
        ui.label("La captura se habilitará cuando el motor de audio esté integrado.");

        ui.separator();
        ui.heading("Sesiones recientes");
        ui.label("Aún no hay grabaciones.");
    }

    fn placeholder_page(&self, ui: &mut egui::Ui) {
        let message = match self.active_page {
            Page::Library => "Las sesiones locales aparecerán aquí.",
            Page::Transcripts => "Las transcripciones aparecerán aquí.",
            Page::Settings => "Los ajustes de audio, Whisper, privacidad y almacenamiento aparecerán aquí.",
            Page::Activity => "Los eventos de captura y transcripción aparecerán aquí.",
            Page::Studio => unreachable!(),
        };

        ui.label(message);
    }
}

impl eframe::App for TranscriptorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.navigation(ui);
        self.header(ui);

        egui::CentralPanel::default().show_inside(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                match self.active_page {
                    Page::Studio => self.studio(ui),
                    _ => self.placeholder_page(ui),
                }
            });
        });
    }
}

fn device_summary(
    devices: &[transcriptor_audio::AudioDevice],
    error: Option<&str>,
    empty: &str,
) -> String {
    if let Some(error) = error {
        return format!("No se pudo consultar: {error}");
    }

    match devices.first() {
        Some(device) => {
            let default = if device.is_default {
                " (predeterminado)"
            } else {
                ""
            };

            if devices.len() > 1 {
                format!("{}{} y {} más", device.name, default, devices.len() - 1)
            } else {
                format!("{}{}", device.name, default)
            }
        }
        None => empty.to_owned(),
    }
}
