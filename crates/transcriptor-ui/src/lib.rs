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
    selected_input: Option<String>,
}

impl TranscriptorApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let audio_inventory = transcriptor_audio::AudioInventory::discover();
        let selected_input = preferred_input(&audio_inventory);

        Self {
            active_page: Page::Studio,
            audio_inventory,
            selected_input,
        }
    }

    fn refresh_audio_inventory(&mut self) {
        self.audio_inventory = transcriptor_audio::AudioInventory::discover();

        self.selected_input = reconcile_selected_input(
            self.selected_input.as_deref(),
            &self.audio_inventory,
        );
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

    fn studio(&mut self, ui: &mut egui::Ui) {
        if ui.button("Actualizar dispositivos").clicked() {
            self.refresh_audio_inventory();
        }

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
                ui.label("Dispositivo de entrada");

                let selected_label = self.selected_input.as_deref().unwrap_or("Sin dispositivo");
                egui::ComboBox::from_label("Entrada")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for device in &self.audio_inventory.inputs {
                            let label = if device.is_default {
                                format!("{} (predeterminado)", device.name)
                            } else {
                                device.name.clone()
                            };
                            ui.selectable_value(
                                &mut self.selected_input,
                                Some(device.name.clone()),
                                label,
                            );
                        }
                    });

                ui.label(input_status);
            });

            columns[1].group(|ui| {
                ui.heading("Audio del sistema");
                ui.label("Loopback WASAPI · salida predeterminada");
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

        egui::CentralPanel::default().show(ui, |ui| {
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


fn preferred_input(inventory: &transcriptor_audio::AudioInventory) -> Option<String> {
    inventory
        .inputs
        .iter()
        .find(|device| device.is_default)
        .or_else(|| inventory.inputs.first())
        .map(|device| device.name.clone())
}

fn reconcile_selected_input(
    previous: Option<&str>,
    inventory: &transcriptor_audio::AudioInventory,
) -> Option<String> {
    if let Some(previous) = previous
        && inventory.inputs.iter().any(|device| device.name == previous)
    {
        return Some(previous.to_owned());
    }

    preferred_input(inventory)
}

#[cfg(test)]
mod tests {
    use super::{preferred_input, reconcile_selected_input};
    use transcriptor_audio::{AudioDevice, AudioInventory};

    fn inventory(inputs: &[(&str, bool)]) -> AudioInventory {
        AudioInventory {
            inputs: inputs
                .iter()
                .map(|(name, is_default)| AudioDevice {
                    name: (*name).to_owned(),
                    is_default: *is_default,
                })
                .collect(),
            outputs: Vec::new(),
            input_error: None,
            output_error: None,
        }
    }

    #[test]
    fn preferred_input_uses_default_device() {
        let inventory = inventory(&[("USB microphone", false), ("Headset", true)]);
        assert_eq!(preferred_input(&inventory).as_deref(), Some("Headset"));
    }

    #[test]
    fn preferred_input_falls_back_to_first_available_device() {
        let inventory = inventory(&[("USB microphone", false), ("Headset", false)]);
        assert_eq!(preferred_input(&inventory).as_deref(), Some("USB microphone"));
    }

    #[test]
    fn preferred_input_is_none_when_inventory_is_empty() {
        assert_eq!(preferred_input(&inventory(&[])), None);
    }

    #[test]
    fn refresh_preserves_selected_device_when_it_still_exists() {
        let inventory = inventory(&[("USB microphone", false), ("Headset", true)]);
        assert_eq!(
            reconcile_selected_input(Some("USB microphone"), &inventory).as_deref(),
            Some("USB microphone")
        );
    }

    #[test]
    fn refresh_falls_back_to_default_when_selected_device_disappears() {
        let inventory = inventory(&[("USB microphone", false), ("Headset", true)]);
        assert_eq!(
            reconcile_selected_input(Some("Disconnected microphone"), &inventory).as_deref(),
            Some("Headset")
        );
    }
}
