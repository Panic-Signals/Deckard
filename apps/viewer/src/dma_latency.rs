use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const DMA_LATENCY_PATH: &str = "/dev/cpu_dma_latency";

static MANAGER: Mutex<DmaLatencyManager> = Mutex::new(DmaLatencyManager::const_new());

/// Holds an open `/dev/cpu_dma_latency` file descriptor while enabled.
///
/// The kernel enforces the latency target only while the fd is open; dropping the
/// file (or process exit) restores default CPU C-states automatically.
pub struct DmaLatencyManager {
    path: PathBuf,
    handle: Option<File>,
}

impl DmaLatencyManager {
    const fn const_new() -> Self {
        Self { path: PathBuf::new(), handle: None }
    }

    pub fn new() -> Self {
        Self::with_path(PathBuf::from(DMA_LATENCY_PATH))
    }

    pub fn with_path(path: PathBuf) -> Self {
        Self { path, handle: None }
    }

    /// Checks if the current user has permission to toggle DMA latency.
    pub fn is_available() -> bool {
        Self::is_available_at(Path::new(DMA_LATENCY_PATH))
    }

    fn is_available_at(path: &Path) -> bool {
        OpenOptions::new().write(true).open(path).is_ok()
    }

    /// Enables or disables the 0us DMA latency lock.
    pub fn set_enabled(&mut self, enable: bool) -> io::Result<()> {
        if enable {
            if self.handle.is_some() {
                return Ok(());
            }
            let mut file = OpenOptions::new().write(true).open(&self.path)?;
            // Kernel expects a 32-bit signed integer in native endianness (0 = 0 microseconds).
            file.write_all(&0_i32.to_ne_bytes())?;
            file.flush()?;
            self.handle = Some(file);
        } else {
            // Dropping the File closes the fd and restores default CPU C-states.
            self.handle = None;
        }
        Ok(())
    }

    pub fn is_enabled(&self) -> bool {
        self.handle.is_some()
    }
}

impl Default for DmaLatencyManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns whether `/dev/cpu_dma_latency` can be written by this process.
pub fn is_available() -> bool {
    DmaLatencyManager::is_available()
}

/// Enables or disables the process-wide DMA latency lock.
pub fn set_enabled(enable: bool) -> io::Result<()> {
    let mut manager = MANAGER.lock().unwrap_or_else(|e| e.into_inner());
    if manager.path.as_os_str().is_empty() {
        *manager = DmaLatencyManager::new();
    }
    manager.set_enabled(enable)
}

/// Returns whether the process-wide DMA latency lock is currently held.
pub fn is_enabled() -> bool {
    let manager = MANAGER.lock().unwrap_or_else(|e| e.into_inner());
    manager.is_enabled()
}

pub(crate) fn apply_saved_setting(enabled: bool) {
    if !cfg!(target_os = "linux") {
        return;
    }
    if !enabled {
        return;
    }
    if let Err(err) = set_enabled(true) {
        eprintln!("cpu_dma_latency: failed to enable: {err}");
    }
}

pub(crate) fn apply_toggle(settings: &mut crate::settings::Settings, enable: bool) -> Result<(), String> {
    set_enabled(enable).map_err(|err| format!("CPU DMA latency: {err}"))?;
    settings.low_latency_cpu_dma = enable;
    Ok(())
}

impl crate::App {
    /// Apply the saved DMA latency setting at startup.
    pub(crate) fn apply_dma_latency_setting(&self) {
        apply_saved_setting(self.settings.low_latency_cpu_dma);
    }

    /// Audio-preferences row for the CPU DMA latency toggle.
    pub(crate) fn dma_latency_preference(&mut self, ui: &mut eframe::egui::Ui) {
        if !cfg!(target_os = "linux") {
            return;
        }
        ui.label("CPU latency");
        let available = is_available();
        let mut enabled = self.settings.low_latency_cpu_dma;
        let response = ui.add_enabled(available, eframe::egui::Checkbox::new(&mut enabled, "Disable CPU deep sleep (0µs DMA latency)"));
        let response = response.on_hover_text(
            "Prevents CPU C-state transitions to eliminate audio dropouts/xruns while Deckard is running. Increases power draw.",
        );
        if !available {
            response.on_disabled_hover_text(
                "Requires write access to /dev/cpu_dma_latency (install via .deb/.rpm or add user to the 'audio' group).",
            );
        }
        ui.end_row();
        if enabled != self.settings.low_latency_cpu_dma {
            match apply_toggle(&mut self.settings, enabled) {
                Ok(()) => {
                    self.settings.save();
                }
                Err(err) => {
                    self.error = Some(err);
                }
            }
        }
    }
}
