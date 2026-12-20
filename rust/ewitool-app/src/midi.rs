//! MIDI port listing and connections (port of the port handling in
//! `MidiHandler.java` / `PortsItemEventHandler.java`), using midir, which
//! talks to CoreMIDI on macOS and WinMM on Windows.
//!
//! Incoming messages arrive on a midir thread and are handed to the UI
//! through a channel; the UI is woken up so it can process them.
//!
//! Ports are identified by a label: the port's name, with " #2", " #3", …
//! added when several ports share a name (macOS names every unnamed external
//! device in Audio MIDI Setup "New external device").

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui;
use ewitool_core::sysex;
use midir::{
    Ignore, MidiInput, MidiInputConnection, MidiInputPort, MidiOutput, MidiOutputConnection,
    MidiOutputPort,
};

const CLIENT: &str = "EWITool2";

/// Give duplicate names a " #n" suffix so every label is unique.
fn unique_labels(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    names
        .into_iter()
        .map(|name| {
            let n = seen.entry(name.clone()).or_default();
            *n += 1;
            if *n == 1 {
                name
            } else {
                format!("{name} #{n}")
            }
        })
        .collect()
}

fn input_ports(input: &MidiInput) -> Vec<(String, MidiInputPort)> {
    let ports = input.ports();
    let names = ports
        .iter()
        .map(|p| input.port_name(p).unwrap_or_else(|_| "(unnamed)".into()));
    unique_labels(names).into_iter().zip(ports).collect()
}

fn output_ports(output: &MidiOutput) -> Vec<(String, MidiOutputPort)> {
    let ports = output.ports();
    let names = ports
        .iter()
        .map(|p| output.port_name(p).unwrap_or_else(|_| "(unnamed)".into()));
    unique_labels(names).into_iter().zip(ports).collect()
}

/// For a Bluetooth MIDI port chosen on one side (In or Out), the same
/// device's port on the other side: macOS names both "<device> Bluetooth",
/// Windows "<device> (Bluetooth MIDI IN)" / "… OUT)". `None` for other ports,
/// whose In and Out often belong to different devices.
pub fn bluetooth_partner(name: &str, others: &[String]) -> Option<usize> {
    if !name.to_ascii_lowercase().contains("bluetooth") {
        return None;
    }
    let swapped = if name.contains("MIDI IN") {
        name.replace("MIDI IN", "MIDI OUT")
    } else {
        name.replace("MIDI OUT", "MIDI IN")
    };
    others
        .iter()
        .position(|o| *o == name)
        .or_else(|| others.iter().position(|o| *o == swapped))
}

/// Which ports to choose after listing them again: the one new In and one
/// new Out port if exactly one of each appeared (a Bluetooth MIDI adapter
/// just connected), otherwise the ones chosen before (`keep_*`).
pub fn pick_ports(
    old_ins: &[String],
    old_outs: &[String],
    ins: &[String],
    outs: &[String],
    keep_in: Option<String>,
    keep_out: Option<String>,
) -> (Option<String>, Option<String>) {
    let added = |now: &[String], before: &[String]| {
        let mut fresh = now.iter().filter(|p| !before.contains(p));
        match (fresh.next(), fresh.next()) {
            (Some(p), None) => Some(p.clone()),
            _ => None,
        }
    };
    match (added(ins, old_ins), added(outs, old_outs)) {
        (Some(i), Some(o)) => (Some(i), Some(o)),
        _ => (keep_in, keep_out),
    }
}

/// Labels of the MIDI input and output ports currently available.
pub fn list_ports() -> Result<(Vec<String>, Vec<String>), String> {
    let input = MidiInput::new(CLIENT).map_err(|e| e.to_string())?;
    let output = MidiOutput::new(CLIENT).map_err(|e| e.to_string())?;
    let ins = input_ports(&input).into_iter().map(|(l, _)| l).collect();
    let outs = output_ports(&output).into_iter().map(|(l, _)| l).collect();
    Ok((ins, outs))
}

/// The MIDI channel (0-15) the EWI was last heard playing on; channel 1
/// (0) until then, the EWI4000s's default.
static EWI_CHANNEL: AtomicU8 = AtomicU8::new(0);

/// The channel to send the EWI Program Changes on (see [`EWI_CHANNEL`]).
pub fn ewi_channel() -> u8 {
    EWI_CHANNEL.load(Ordering::Relaxed)
}

/// How often [`PortWatch`] looks at the port list.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(2);

/// Notices when the EWI's ports disappear and come back. Sending to a port
/// that has gone away doesn't fail on macOS, so without this a dropped
/// Bluetooth link (the MD1 loses power with the EWI) or a pulled cable
/// would go unnoticed. One MIDI client is kept for listing rather than
/// making a new one every check.
pub struct PortWatch {
    input: MidiInput,
    output: MidiOutput,
    next: Instant,
}

impl PortWatch {
    pub fn new() -> Option<Self> {
        Some(Self {
            input: MidiInput::new(CLIENT).ok()?,
            output: MidiOutput::new(CLIENT).ok()?,
            next: Instant::now() + WATCH_INTERVAL,
        })
    }

    /// Every [`WATCH_INTERVAL`]: whether both labelled ports exist.
    /// `None` between checks.
    pub fn check(&mut self, in_label: &str, out_label: &str) -> Option<bool> {
        let now = Instant::now();
        if now < self.next {
            return None;
        }
        self.next = now + WATCH_INTERVAL;
        let has_in = input_ports(&self.input).iter().any(|(l, _)| l == in_label);
        let has_out = output_ports(&self.output)
            .iter()
            .any(|(l, _)| l == out_label);
        Some(has_in && has_out)
    }
}

/// Open MIDI connections. Either side may be missing.
#[derive(Default)]
pub struct Midi {
    input: Option<(String, MidiInputConnection<()>)>,
    output: Option<(String, MidiOutputConnection)>,
    received: Option<Receiver<Vec<u8>>>,
}

impl Midi {
    /// Connect to the labelled ports. Returns the connections that worked
    /// and a description of any that didn't.
    pub fn connect(
        in_label: Option<&str>,
        out_label: Option<&str>,
        ctx: &egui::Context,
    ) -> (Self, Vec<String>) {
        let mut midi = Self::default();
        let mut errors = Vec::new();

        if let Some(label) = in_label {
            let ctx = ctx.clone();
            let (tx, rx) = mpsc::channel();
            let on_message = move |msg: &[u8]| {
                // Only SysEx matters to this app; skip note/controller traffic.
                // Notes and controllers only show which channel the EWI
                // plays on (for Program Changes).
                if let Some(&status @ 0x80..=0xEF) = msg.first() {
                    EWI_CHANNEL.store(status & 0x0F, Ordering::Relaxed);
                }
                if msg.first() == Some(&0xF0) {
                    log_msg("in", msg, None);
                    let _ = tx.send(msg.to_vec());
                    ctx.request_repaint();
                }
            };
            match open_input(label, on_message) {
                Ok(conn) => {
                    midi.input = Some((label.to_string(), conn));
                    midi.received = Some(rx);
                }
                Err(e) => errors.push(format!("MIDI In \"{label}\": {e}")),
            }
        }
        if let Some(label) = out_label {
            match open_output(label) {
                Ok(conn) => midi.output = Some((label.to_string(), conn)),
                Err(e) => errors.push(format!("MIDI Out \"{label}\": {e}")),
            }
        }
        (midi, errors)
    }

    pub fn in_name(&self) -> Option<&str> {
        self.input.as_ref().map(|(n, _)| n.as_str())
    }

    pub fn out_name(&self) -> Option<&str> {
        self.output.as_ref().map(|(n, _)| n.as_str())
    }

    pub fn is_connected(&self) -> bool {
        self.input.is_some() && self.output.is_some()
    }

    pub fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        let (_, conn) = self.output.as_mut().ok_or("no MIDI Out port is open")?;
        let result = conn.send(bytes).map_err(|e| e.to_string());
        log_msg("out", bytes, result.as_ref().err());
        result
    }

    /// Messages received since the last call.
    pub fn take_received(&self) -> Vec<Vec<u8>> {
        self.received
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default()
    }
}

/// Dev aid: `EWITOOL_LOG=midi` prints every SysEx message sent and
/// received to stderr, with the time since start (on iOS: launch with
/// `xcrun devicectl device process launch --console --environment-variables
/// '{"EWITOOL_LOG":"midi"}' …`).
fn log_msg(dir: &str, bytes: &[u8], err: Option<&String>) {
    use std::sync::OnceLock;
    static ON: OnceLock<Option<Instant>> = OnceLock::new();
    let Some(start) = ON
        .get_or_init(|| (std::env::var("EWITOOL_LOG").as_deref() == Ok("midi")).then(Instant::now))
    else {
        return;
    };
    let head: Vec<String> = bytes.iter().take(12).map(|b| format!("{b:02x}")).collect();
    let err = err.map(|e| format!("  ERROR {e}")).unwrap_or_default();
    eprintln!(
        "[{:8.3}] {dir:3} {:4} bytes: {}{}{err}",
        start.elapsed().as_secs_f64(),
        bytes.len(),
        head.join(" "),
        if bytes.len() > 12 { " …" } else { "" },
    );
}

const NOT_FOUND: &str = "port not found (is the device plugged in?)";

fn open_input(
    label: &str,
    mut on_message: impl FnMut(&[u8]) + Send + 'static,
) -> Result<MidiInputConnection<()>, String> {
    let mut input = MidiInput::new(CLIENT).map_err(|e| e.to_string())?;
    // The app needs SysEx, which some backends filter by default.
    input.ignore(Ignore::None);
    let (_, port) = input_ports(&input)
        .into_iter()
        .find(|(l, _)| l == label)
        .ok_or(NOT_FOUND)?;
    input
        .connect(
            &port,
            "EWITool2 In",
            move |_time, msg, _| on_message(msg),
            (),
        )
        .map_err(|e| e.to_string())
}

fn open_output(label: &str) -> Result<MidiOutputConnection, String> {
    let output = MidiOutput::new(CLIENT).map_err(|e| e.to_string())?;
    let (_, port) = output_ports(&output)
        .into_iter()
        .find(|(l, _)| l == label)
        .ok_or(NOT_FOUND)?;
    output
        .connect(&port, "EWITool2 Out")
        .map_err(|e| e.to_string())
}

/// Command-line diagnostic (`ewitool2 --midi-check [text]`): list the ports
/// and listen on every input. With `text`, also send an identity request to
/// the outputs whose label contains it, and print any SysEx replies.
pub fn diagnose(filter: Option<&str>) -> Result<(), String> {
    let (ins, outs) = list_ports()?;
    println!("MIDI In ports:  {ins:?}");
    println!("MIDI Out ports: {outs:?}");
    let Some(filter) = filter else {
        println!("Add part of an Out port's name to send it an identity request.");
        return Ok(());
    };

    let (tx, rx) = mpsc::channel();
    let mut listeners = Vec::new();
    for label in &ins {
        let (tx, port) = (tx.clone(), label.clone());
        match open_input(label, move |msg| {
            let _ = tx.send((port.clone(), msg.to_vec()));
        }) {
            Ok(conn) => listeners.push(conn),
            Err(e) => println!("Could not open In \"{label}\": {e}"),
        }
    }
    for label in outs.iter().filter(|l| l.contains(filter)) {
        match open_output(label)
            .and_then(|mut c| c.send(&sysex::DEVICE_ID_REQUEST).map_err(|e| e.to_string()))
        {
            Ok(()) => println!("Sent identity request to \"{label}\""),
            Err(e) => println!("Could not send to \"{label}\": {e}"),
        }
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut replies = 0;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok((port, msg)) = rx.recv_timeout(left) else {
            break;
        };
        if msg.first() != Some(&0xF0) {
            continue;
        }
        replies += 1;
        let hex: Vec<String> = msg.iter().map(|b| format!("{b:02x}")).collect();
        let id = sysex::parse_device_id(&msg);
        println!("Reply on \"{port}\": {} -> {id:?}", hex.join(" "));
    }
    if replies == 0 {
        println!("No SysEx replies within 3 seconds.");
    }
    drop(listeners);
    Ok(())
}

/// A plain blocking connection to the device on one In/Out port pair, for
/// command-line tools.
pub struct Link {
    _input: MidiInputConnection<()>,
    output: MidiOutputConnection,
    rx: Receiver<Vec<u8>>,
}

impl Link {
    pub fn open(port: &str) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let input = open_input(port, move |msg| {
            let _ = tx.send(msg.to_vec());
        })
        .map_err(|e| format!("MIDI In \"{port}\": {e}"))?;
        let output = open_output(port).map_err(|e| format!("MIDI Out \"{port}\": {e}"))?;
        Ok(Self {
            _input: input,
            output,
            rx,
        })
    }

    pub fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.output.send(bytes).map_err(|e| e.to_string())
    }

    /// Run a fetch to completion, calling `progress` after each patch.
    pub fn fetch(
        &mut self,
        mut fetcher: ewitool_core::fetch::Fetcher,
        mut progress: impl FnMut(usize),
    ) -> Result<ewitool_core::Bank, String> {
        use ewitool_core::fetch::Step;
        loop {
            match fetcher.poll(Instant::now()) {
                Step::Send(bytes) => self.send(&bytes)?,
                Step::Wait => {
                    if let Ok(msg) = self.rx.recv_timeout(Duration::from_millis(10)) {
                        if fetcher.receive(&msg) {
                            progress(fetcher.received());
                        }
                    }
                }
                Step::Done => return Ok(fetcher.into_bank()),
                Step::Failed(why) => return Err(why),
            }
        }
    }
}

/// Command-line fetch (`ewitool2 --fetch <port> <file.syx>`): read all 100
/// patches from the EWI on the In and Out ports labelled `port` and save
/// them as a new `.syx` file. Only reads from the EWI.
pub fn fetch_to_file(port: &str, file: &std::path::Path) -> Result<(), String> {
    let started = Instant::now();
    let bank = Link::open(port)?.fetch(ewitool_core::fetch::Fetcher::new(), |n| {
        if n % 10 == 0 {
            println!("{n} of 100");
        }
    })?;
    ewitool_core::patch_set::save_syx(file, &bank.patches()).map_err(|e| e.to_string())?;
    println!(
        "Fetched {} patches in {:.1}s into {}",
        bank.len(),
        started.elapsed().as_secs_f32(),
        file.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{bluetooth_partner, pick_ports, unique_labels};

    fn s(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn bluetooth_in_and_out_go_together() {
        let outs = s(&[
            "Proteus 1",
            "Xvive MD1 Bluetooth",
            "AE-20 (Bluetooth MIDI OUT)",
        ]);
        assert_eq!(bluetooth_partner("Xvive MD1 Bluetooth", &outs), Some(1));
        assert_eq!(
            bluetooth_partner("AE-20 (Bluetooth MIDI IN)", &outs),
            Some(2)
        );
        let ins = s(&["AE-20 (Bluetooth MIDI IN)"]);
        assert_eq!(
            bluetooth_partner("AE-20 (Bluetooth MIDI OUT)", &ins),
            Some(0)
        );
        // Not Bluetooth, or no partner: nothing chosen for the other side.
        assert_eq!(bluetooth_partner("Proteus 1", &outs), None);
        assert_eq!(bluetooth_partner("Other Bluetooth", &outs), None);
    }

    #[test]
    fn a_new_bluetooth_adapter_is_chosen() {
        let before = s(&["IAC Driver Bus 1"]);
        let after = s(&["IAC Driver Bus 1", "MD1"]);
        let keep = || (Some("IAC Driver Bus 1".to_string()), None);
        let (ki, ko) = keep();
        assert_eq!(
            pick_ports(&before, &before, &after, &after, ki, ko),
            (Some("MD1".into()), Some("MD1".into()))
        );
        // Nothing new: the choices stay.
        let (ki, ko) = keep();
        assert_eq!(pick_ports(&after, &after, &after, &after, ki, ko), keep());
        // A new In only, or two new ones: can't tell, so the choices stay.
        let (ki, ko) = keep();
        assert_eq!(
            pick_ports(&before, &before, &after, &before, ki, ko),
            keep()
        );
        let two = s(&["IAC Driver Bus 1", "MD1", "MD1 #2"]);
        let (ki, ko) = keep();
        assert_eq!(pick_ports(&before, &before, &two, &two, ki, ko), keep());
    }

    #[test]
    fn duplicate_port_names_get_numbered() {
        let names = [
            "New external device",
            "Korg M1",
            "New external device",
            "New external device",
        ];
        assert_eq!(
            unique_labels(names.map(String::from)),
            [
                "New external device",
                "Korg M1",
                "New external device #2",
                "New external device #3"
            ]
        );
    }
}
