use super::{ColorBackend, amd, generic, nvidia};
use crate::config::GpuChoice;

pub struct Detection {
    pub backend: Box<dyn ColorBackend>,
    pub diagnostics: String,
}

pub fn detect(choice: GpuChoice) -> std::result::Result<Detection, String> {
    let mut log = String::new();
    let mut candidates: Vec<Box<dyn ColorBackend>> = Vec::new();

    if matches!(choice, GpuChoice::Auto | GpuChoice::Amd) {
        match amd::AmdBackend::new() {
            Ok(backend) => {
                log.push_str("ADL: ok\n");
                candidates.push(Box::new(backend));
            }
            Err(e) => log.push_str(&format!("ADL: {e}\n")),
        }
    }
    if matches!(choice, GpuChoice::Auto | GpuChoice::Nvidia) {
        match nvidia::NvidiaBackend::new() {
            Ok(backend) => {
                log.push_str("NVAPI: ok\n");
                candidates.push(Box::new(backend));
            }
            Err(e) => log.push_str(&format!("NVAPI: {e}\n")),
        }
    }

    if choice == GpuChoice::Auto && candidates.len() == 2 {
        log.push_str("Ambos backends ativos; usando AMD (force `gpu` para trocar).\n");
        candidates.remove(1);
    }
    if candidates.is_empty() && matches!(choice, GpuChoice::Auto | GpuChoice::Generic) {
        match generic::GenericBackend::new() {
            Ok(backend) => {
                log.push_str("Genérico (curva de gamma do Windows): ok\n");
                candidates.push(Box::new(backend));
            }
            Err(e) => log.push_str(&format!("Genérico: {e}\n")),
        }
    }

    let mut backend = candidates
        .into_iter()
        .next()
        .ok_or_else(|| format!("Nenhum backend disponível.\n{log}"))?;
    let displays = backend.displays().map_err(|e| format!("{e}\n{log}"))?;
    log.push_str(&format!(
        "{} display(s) via {:?}\n",
        displays.len(),
        backend.vendor()
    ));
    Ok(Detection {
        backend,
        diagnostics: log,
    })
}
