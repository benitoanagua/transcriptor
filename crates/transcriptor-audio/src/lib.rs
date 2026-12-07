use cpal::traits::{DeviceTrait, HostTrait};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioInventory {
    pub inputs: Vec<AudioDevice>,
    pub outputs: Vec<AudioDevice>,
    pub input_error: Option<String>,
    pub output_error: Option<String>,
}

impl AudioInventory {
    pub fn discover() -> Self {
        let host = cpal::default_host();
        let default_input = host.default_input_device().and_then(|device| device.name().ok());
        let default_output = host.default_output_device().and_then(|device| device.name().ok());

        let (inputs, input_error) = collect_devices(host.input_devices(), default_input.as_deref());
        let (outputs, output_error) = collect_devices(host.output_devices(), default_output.as_deref());

        Self {
            inputs,
            outputs,
            input_error,
            output_error,
        }
    }
}

fn collect_devices<I>(
    devices: Result<I, cpal::DevicesError>,
    default_name: Option<&str>,
) -> (Vec<AudioDevice>, Option<String>)
where
    I: IntoIterator<Item = cpal::Device>,
{
    match devices {
        Ok(devices) => {
            let mut found = Vec::new();
            for device in devices {
                if let Ok(name) = device.name() {
                    let is_default = default_name == Some(name.as_str());
                    if !found.iter().any(|existing: &AudioDevice| existing.name == name) {
                        found.push(AudioDevice { name, is_default });
                    }
                }
            }
            (found, None)
        }
        Err(error) => (Vec::new(), Some(error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_defaults_to_empty_without_discovery() {
        let inventory = AudioInventory::default();
        assert!(inventory.inputs.is_empty());
        assert!(inventory.outputs.is_empty());
        assert!(inventory.input_error.is_none());
        assert!(inventory.output_error.is_none());
    }
}
