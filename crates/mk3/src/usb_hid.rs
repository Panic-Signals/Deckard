//! The panel's HID interface through usbfs, for systems without hidraw (the Maschine+'s
//! own Linux): interrupt transfers for reports, HID class requests for feature reports.
//! The interface, endpoints and the standalone command are the ones NI documents for
//! the Maschine+ panel (`ni-maschine-plus-demo`).

use std::time::Duration;

use nusb::MaybeFuture;
use nusb::transfer::{ControlIn, ControlOut, ControlType, In, Interrupt, Out, Recipient};

/// The panel's HID interface, and its interrupt endpoints.
pub const HID_INTERFACE: u8 = 5;
pub const EP_IN: u8 = 0x84;
pub const EP_OUT: u8 = 0x03;

/// HID class requests (USB HID 1.11, 7.2), and the feature report type.
const GET_REPORT: u8 = 0x01;
const SET_REPORT: u8 = 0x09;
const FEATURE: u16 = 0x0300;

const TIMEOUT: Duration = Duration::from_secs(1);

/// Output report 0xF4 with command `01 40 02`: the panel in standalone mode, as Maschine
/// sets it when it starts.
pub fn standalone_report() -> [u8; 33] {
    let mut r = [0u8; 33];
    r[..4].copy_from_slice(&[0xF4, 0x01, 0x40, 0x02]);
    r
}

/// A control request's SETUP fields.
#[derive(Debug, PartialEq)]
pub struct SetupPacket {
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
}

/// GET_REPORT for feature report `id` (class, interface, device to host).
pub fn get_feature_setup(id: u8) -> SetupPacket {
    SetupPacket { request_type: 0xA1, request: GET_REPORT, value: FEATURE | u16::from(id), index: u16::from(HID_INTERFACE) }
}

/// SET_REPORT for feature report `id` (class, interface, host to device).
pub fn set_feature_setup(id: u8) -> SetupPacket {
    SetupPacket { request_type: 0x21, request: SET_REPORT, value: FEATURE | u16::from(id), index: u16::from(HID_INTERFACE) }
}

/// The panel's HID interface, claimed from usbfs.
pub struct UsbHid {
    iface: nusb::Interface,
    input: nusb::Endpoint<Interrupt, In>,
    output: std::sync::Mutex<nusb::Endpoint<Interrupt, Out>>,
}

impl UsbHid {
    /// The first `17cc:product`'s HID interface, taken from the kernel's HID driver if it
    /// holds it.
    pub fn open(product: u16) -> Result<UsbHid, String> {
        let info = nusb::list_devices()
            .wait()
            .map_err(|e| e.to_string())?
            .find(|d| d.vendor_id() == crate::VENDOR && d.product_id() == product)
            .ok_or(crate::display::NO_CONTROLLER)?;
        let dev = info.open().wait().map_err(|e| e.to_string())?;
        let iface = dev.detach_and_claim_interface(HID_INTERFACE).wait().map_err(|e| format!("the panel is in use: {e}"))?;
        let input = iface.endpoint::<Interrupt, In>(EP_IN).map_err(|e| e.to_string())?;
        let output = iface.endpoint::<Interrupt, Out>(EP_OUT).map_err(|e| e.to_string())?;
        Ok(UsbHid { iface, input, output: std::sync::Mutex::new(output) })
    }

    /// One input report into `buf`, waiting up to `timeout_ms`: its length, 0 if none came.
    pub fn read(&mut self, timeout_ms: i32, buf: &mut [u8]) -> Result<usize, String> {
        while self.input.pending() < 2 {
            let b = self.input.allocate(self.input.max_packet_size());
            self.input.submit(b);
        }
        let wait = Duration::from_millis(timeout_ms.max(0) as u64);
        let Some(done) = self.input.wait_next_complete(wait) else { return Ok(0) };
        done.status.map_err(|e| e.to_string())?;
        let n = done.actual_len.min(buf.len());
        buf[..n].copy_from_slice(&done.buffer[..n]);
        Ok(n)
    }

    /// Send an output report (its id first).
    pub fn write(&self, report: &[u8]) -> Result<(), String> {
        let mut output = self.output.lock().map_err(|e| e.to_string())?;
        output.submit(report.to_vec().into());
        let done = output.wait_next_complete(TIMEOUT).ok_or("panel write timed out")?;
        done.status.map_err(|e| e.to_string())
    }

    /// Feature report `id`, its id first.
    pub fn get_feature(&self, id: u8) -> Result<Vec<u8>, String> {
        let s = get_feature_setup(id);
        let req = ControlIn {
            control_type: ControlType::Class,
            recipient: Recipient::Interface,
            request: s.request,
            value: s.value,
            index: s.index,
            length: 64,
        };
        self.iface.control_in(req, TIMEOUT).wait().map_err(|e| e.to_string())
    }

    /// Write a feature report (its id first).
    pub fn set_feature(&self, report: &[u8]) -> Result<(), String> {
        let s = set_feature_setup(*report.first().ok_or("empty feature report")?);
        let req = ControlOut {
            control_type: ControlType::Class,
            recipient: Recipient::Interface,
            request: s.request,
            value: s.value,
            index: s.index,
            data: report,
        };
        self.iface.control_out(req, TIMEOUT).wait().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
#[path = "usb_hid_tests.rs"]
mod tests;
