//! The backend for a system without app capture.

use crate::{AppInfo, CaptureStream, DataFn, ErrorFn, Format, Target};

const NOT_AVAILABLE: &str = "App capture isn't available on this system";

pub fn apps_impl() -> Result<Vec<AppInfo>, String> {
    Err(NOT_AVAILABLE.into())
}

pub fn open_impl(_target: &Target, _data: DataFn, _error: ErrorFn) -> Result<(CaptureStream, Format), String> {
    Err(NOT_AVAILABLE.into())
}
