#![cfg_attr(windows, windows_subsystem = "windows")]
use common::*;
use eframe::egui::{self, Color32, RichText};
use platform::*;
use std::sync::mpsc::{self, Receiver};
const MINT: Color32 = Color32::from_rgb(89, 220, 187);
#[derive(Default)]
struct App {
    state: Option<Snapshot>,
    draft: Option<Config>,
    tab: usize,
    capture: Option<usize>,
    pending: Option<(String, Request)>,
    busy: Option<Receiver<Result<Snapshot, String>>>,
    notice: String,
}
impl App {
    fn run(&mut self, req: Request) {
        let (tx, rx) = mpsc::channel();
        self.busy = Some(rx);
        self.notice = "Warte auf Systemzugriff …".into();
        std::thread::spawn(move || {
            let _ = tx.send(submit(req).map_err(|e| e.to_string()));
        });
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            match rx.try_recv() {
                Ok(result) => {
                    self.busy = None;
                    match result {
                        Ok(s) => {
                            self.notice = if s.message.is_empty() {
                                "Systemdaten aktualisiert".into()
                            } else {
                                s.message.clone()
                            };
                            let mut draft = s
                                .config
                                .clone()
                                .unwrap_or_else(|| Config::new(s.entries.clone()));
                            if s.config.is_none() {
                                draft.suggest_ukis(&s.entries);
                            }
                            self.draft = Some(draft);
                            self.state = Some(s);
                            self.capture = None
                        }
                        Err(e) => self.notice = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.busy = None;
                    self.notice = "Helfer beendet".into()
                }
                _ => {}
            }
        }
    }
    fn body(&mut self, ui: &mut egui::Ui) {
        let Some(s) = &self.state else {
            ui.add_space(60.);
            ui.heading("Deine Systeme an einem Ort");
            ui.label("Lies die UEFI-Einträge und die gemeinsame Konfiguration ein.");
            ui.label("Dafür benötigt der lokale Helfer Administratorrechte.");
            ui.add_space(20.);
            if ui.button("   Systeme erkennen   ").clicked() {
                self.run(Request::Scan)
            }
            return;
        };
        let c = self.draft.as_mut().unwrap();
        let mut next = None;
        let installed = s.installed.is_some();
        let dirty = installed && s.config.as_ref() != Some(c);
        if dirty {
            ui.colored_label(
                Color32::GOLD,
                "Entwurf noch nicht bestätigt. Unter „Hotkeys & Start“ speichern.",
            );
        }
        let mut ask = |label: &str, r: Request| next = Some((label.to_string(), r));
        match self.tab {
            0 => {
                ui.heading("Betriebssysteme");
                ui.label("„Starten“ umgeht RustBoot einmalig. Für einen Tastentest „Installation“ öffnen.");
                ui.add_space(14.);
                for e in &s.entries {
                    let shown = if installed {
                        s.config.as_ref()
                    } else {
                        Some(&*c)
                    };
                    let item = shown.and_then(|cfg| {
                        cfg.entries
                            .iter()
                            .find(|x| x.resolve(&s.entries) == Some(e))
                    });
                    egui::Frame::group(ui.style()).show(ui,|ui|{
ui.set_min_width(ui.available_width());
ui.horizontal(|ui|{
ui.vertical(|ui|{ui.strong(item.map_or(&e.name,|x|&x.name));
ui.small(if e.uki {format!("UKI   {}",e.path)} else {format!("Boot{:04X}   {}",e.boot_id,e.path)});});
ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
if e.uki {ui.label("Über RustBoot");} else {
if ui.button("Starten").clicked(){ask(&format!("Jetzt in {} neu starten? Speichere vorher offene Dokumente.",e.name),Request::Boot(e.clone()))}
if s.current==Some(e.boot_id){ui.colored_label(MINT,"Aktuell");}}
if let Some(i)=item{ui.monospace(&i.hotkey);if shown.and_then(|cfg| cfg.entries.get(cfg.default_entry))==Some(i){ui.label("Standard");}}
});});});
                    ui.add_space(6.);
                }
                if ui
                    .add_enabled(s.setup, egui::Button::new("UEFI-Setup öffnen"))
                    .clicked()
                {
                    ask("Jetzt ins Firmware-Setup neu starten?", Request::Firmware)
                }
            }
            1 => {
                ui.heading("Startverhalten");
                if s.entries.iter().any(|e| e.uki) {
                    ui.label("Direktstart per UKI benötigt die aktuelle RustBoot-EFI-Datei. O für Omarchy und L für Limine prüfen und speichern.");
                    if ui
                        .button("UKIs hinzufügen und freie Tasten O / L zuweisen")
                        .clicked()
                    {
                        c.suggest_ukis(&s.entries);
                        self.capture = None;
                    }
                    ui.label(
                        "Bei mehreren Versionen oder belegten Tasten bitte manuell auswählen.",
                    );
                }
                ui.checkbox(&mut c.show_menu, "Bootmenü immer anzeigen");
                ui.add_enabled(
                    !c.show_menu,
                    egui::Slider::new(&mut c.timeout_ms, 250..=10000)
                        .suffix(" ms")
                        .text("Wartezeit"),
                );
                ui.label("Leertaste oder Esc öffnet das Menü. Taste anklicken, dann A–Z, 0–9 oder F1–F12 drücken. Entf löscht.");
                if let Some(i) = self.capture {
                    let k = ui.input(|x| {
                        x.events.iter().find_map(|e| match e {
                            egui::Event::Key {
                                key,
                                pressed: true,
                                repeat: false,
                                ..
                            } if matches!(*key, egui::Key::Delete | egui::Key::Escape)
                                || valid_key(&key.name().to_ascii_uppercase()) =>
                            {
                                Some(*key)
                            }
                            _ => None,
                        })
                    });
                    if let Some(k) = k {
                        let key = if k == egui::Key::Delete {
                            String::new()
                        } else {
                            k.name().to_ascii_uppercase()
                        };
                        if valid_key(&key) {
                            if let Some(e) = c.entries.get_mut(i) {
                                e.hotkey = key
                            } else {
                                c.firmware_setup = key
                            }
                        }
                        self.capture = None;
                    }
                }
                let mut swap = None;
                let mut remove = None;
                let len = c.entries.len();
                for (i, e) in c.entries.iter_mut().enumerate() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut c.default_entry, i, "Standard");
                        ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(160.));
                        bind(ui, &mut self.capture, i, &mut e.hotkey);
                        if ui.add_enabled(i > 0, egui::Button::new("↑")).clicked() {
                            swap = Some((i, i - 1))
                        }
                        if ui
                            .add_enabled(i + 1 < len, egui::Button::new("↓"))
                            .clicked()
                        {
                            swap = Some((i, i + 1))
                        }
                        if ui.button("Entfernen").clicked() {
                            remove = Some(i)
                        }
                    });
                    ui.small(format!(
                        "{}   {}",
                        e.path,
                        if e.resolve(&s.entries).is_some() {
                            ""
                        } else {
                            "Ziel fehlt"
                        }
                    ));
                }
                ui.horizontal(|ui| {
                    ui.label("UEFI-Setup");
                    bind(ui, &mut self.capture, len, &mut c.firmware_setup);
                });
                if let Some((a, b)) = swap {
                    c.entries.swap(a, b);
                    if c.default_entry == a {
                        c.default_entry = b
                    } else if c.default_entry == b {
                        c.default_entry = a
                    }
                    self.capture = None
                }
                if let Some(i) = remove {
                    c.entries.remove(i);
                    if c.default_entry >= i {
                        c.default_entry = c.default_entry.saturating_sub(1)
                    }
                    self.capture = None
                }
                for e in &s.entries {
                    if !c
                        .entries
                        .iter()
                        .any(|x| x.boot_id == e.boot_id && x.same(e))
                        && ui.button(format!("+ {}", e.name)).clicked()
                    {
                        c.entries.push(e.clone());
                        self.capture = None
                    }
                }
                ui.separator();
                let valid = c.validate();
                if let Err(e) = valid {
                    ui.colored_label(Color32::LIGHT_RED, e);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(valid.is_ok() && installed, egui::Button::new("Speichern"))
                        .clicked()
                    {
                        ask(
                            "Gemeinsame Einstellungen auf der EFI-Partition speichern?",
                            Request::Save(c.clone()),
                        )
                    }
                    if ui.button("Importieren").clicked()
                        && let Some(p) = rfd::FileDialog::new().pick_file()
                    {
                        if let Some(new) = std::fs::read(p).ok().and_then(|b| Config::decode(&b)) {
                            *c = new;
                            self.capture = None
                        } else {
                            self.notice = "Ungültige Konfiguration".into()
                        }
                    }
                    if ui.button("Exportieren").clicked()
                        && let Some(p) = rfd::FileDialog::new()
                            .set_file_name("config.json")
                            .save_file()
                    {
                        self.notice = match c
                            .encode()
                            .map_err(String::from)
                            .and_then(|b| std::fs::write(p, b).map_err(|e| e.to_string()))
                        {
                            Ok(_) => "Exportiert".into(),
                            Err(e) => e,
                        }
                    }
                });
                if !installed {
                    ui.label("Bei der Installation werden diese Einstellungen übernommen.");
                }
            }
            _ => {
                ui.heading("Installation und Diagnose");
                ui.label(format!("EFI-Partition   {}", s.esp));
                ui.label(format!(
                    "Secure Boot   {}",
                    match s.secure {
                        Some(true) => "aktiv",
                        Some(false) => "aus",
                        _ => "unbekannt",
                    }
                ));
                ui.label(format!(
                    "Firmware-Setup   {}",
                    if s.setup {
                        "verfügbar"
                    } else {
                        "nicht verfügbar"
                    }
                ));
                ui.label(format!(
                    "RustBoot   {}",
                    s.installed
                        .map(|id| format!(
                            "Boot{id:04X} · {}",
                            if s.active {
                                "an erster Stelle"
                            } else {
                                "registriert, nicht an erster Stelle"
                            }
                        ))
                        .unwrap_or("nicht in BootOrder".into())
                ));
                let id = |v: u16| format!("Boot{v:04X}");
                ui.label(format!(
                    "BootOrder   {}",
                    s.boot_order
                        .iter()
                        .copied()
                        .map(id)
                        .collect::<Vec<_>>()
                        .join(" → ")
                ));
                ui.label(format!(
                    "BootCurrent (dieser Start)   {}",
                    s.current.map(id).as_deref().unwrap_or("unbekannt")
                ));
                ui.label(format!(
                    "BootNext (einmalig)   {}",
                    s.boot_next.map(id).as_deref().unwrap_or("nicht gesetzt")
                ));
                if installed && s.current.is_some() && s.current != s.installed {
                    ui.colored_label(
                        Color32::GOLD,
                        "Die Firmware meldet für diesen Start einen anderen Eintrag als RustBoot.",
                    );
                }
                ui.separator();
                ui.colored_label(Color32::GOLD,"Prototyp · Zuerst in einer VM testen. Bei BitLocker den Wiederherstellungsschlüssel sichern.");
                ui.label(
                    "Änderungen an der Startreihenfolge können eine BitLocker-Abfrage auslösen.",
                );
                let ready = s.secure == Some(false);
                if !installed {
                    if s.config.is_some() {
                        ui.label("RustBoot-Dateien gefunden. Die gespeicherten Einstellungen bleiben erhalten.");
                        if ui
                            .add_enabled(ready, egui::Button::new("UEFI-Eintrag wiederherstellen"))
                            .clicked()
                        {
                            ask(
                                "RustBoot am Ende der Startreihenfolge eintragen? Die EFI-Dateien bleiben unverändert. Ungespeicherte Änderungen werden verworfen.",
                                Request::RestoreEntry,
                            );
                        }
                    }
                    if ui
                        .add_enabled(
                            ready && c.validate().is_ok(),
                            egui::Button::new("RustBoot installieren"),
                        )
                        .clicked()
                    {
                        ask(
                            "EFI-Dateien schreiben und RustBoot am Ende der Startreihenfolge registrieren?",
                            Request::Install(c.clone()),
                        )
                    }
                } else {
                    if ui
                        .add_enabled(
                            ready && !dirty && s.boot_next.is_none(),
                            egui::Button::new("Einmaliger Teststart"),
                        )
                        .clicked()
                    {
                        ask(
                            "Jetzt neu starten und RustBoot einmalig testen?",
                            Request::Test,
                        )
                    }
                    if ui
                        .add_enabled(
                            ready && !dirty && !s.active && s.current == s.installed,
                            egui::Button::new("Dauerhaft aktivieren"),
                        )
                        .clicked()
                    {
                        ask(
                            "RustBoot dauerhaft an die erste Stelle setzen?",
                            Request::Activate,
                        )
                    }
                    ui.label("Aktivierung nach einem erfolgreichen Start über RustBoot möglich.");
                    if ui
                        .add_enabled(ready, egui::Button::new("EFI-Datei reparieren"))
                        .clicked()
                    {
                        ask("RustBoot-EFI-Datei ersetzen?", Request::Repair)
                    }
                    if ui.button("Deinstallieren").clicked() {
                        ask(
                            "RustBoot und seine Konfiguration entfernen?",
                            Request::Remove,
                        )
                    }
                }
            }
        }
        self.pending = next;
    }
}
fn bind(ui: &mut egui::Ui, capture: &mut Option<usize>, i: usize, key: &mut String) {
    let text = if *capture == Some(i) {
        "Taste …"
    } else if key.is_empty() {
        "–"
    } else {
        key.as_str()
    };
    if ui.add_sized([72., 28.], egui::Button::new(text)).clicked() {
        *capture = Some(i)
    }
    ui.menu_button("Auswahl", |ui| {
        *capture = None;
        if ui.button("Löschen").clicked() {
            key.clear();
            ui.close_menu();
        }
        egui::Grid::new(("keys", i)).show(ui, |ui| {
            for (j, label) in ('A'..='Z')
                .chain('0'..='9')
                .map(|k| k.to_string())
                .chain((1..=12).map(|k| format!("F{k}")))
                .enumerate()
            {
                if ui.button(&label).clicked() {
                    *key = label;
                    ui.close_menu();
                }
                if j % 6 == 5 {
                    ui.end_row();
                }
            }
        });
    });
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        let enabled = self.busy.is_none() && self.pending.is_none();
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.busy.is_some() {
                    ui.spinner();
                }
                ui.label(&self.notice);
            });
        });
        egui::SidePanel::left("nav")
            .exact_width(164.)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_space(20.);
                ui.label(RichText::new("RustBoot").size(24.).strong().color(MINT));
                ui.add_space(22.);
                ui.add_enabled_ui(enabled && self.state.is_some(), |ui| {
                    for (i, t) in ["Übersicht", "Hotkeys & Start", "Installation"]
                        .iter()
                        .enumerate()
                    {
                        if ui.selectable_value(&mut self.tab, i, *t).clicked() {
                            self.capture = None
                        }
                        ui.add_space(5.);
                    }
                    ui.separator();
                    if ui.button("Neu einlesen").clicked() {
                        self.pending = Some((
                            "Ungespeicherte Änderungen verwerfen und neu einlesen?".into(),
                            Request::Scan,
                        ))
                    }
                });
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(20.);
            ui.spacing_mut().item_spacing = egui::vec2(10., 12.);
            ui.add_enabled_ui(enabled && self.pending.is_none(), |ui| {
                egui::ScrollArea::both().show(ui, |ui| {
                    if self.pending.is_none() {
                        self.body(ui)
                    }
                });
            });
        });
        if let Some((msg, req)) = self.pending.clone() {
            egui::Window::new("Bestätigung")
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_max_width(360.);
                    ui.label(msg);
                    ui.horizontal(|ui| {
                        if ui.button("Abbrechen").clicked() {
                            self.pending = None
                        }
                        if ui.button("Bestätigen").clicked() {
                            self.pending = None;
                            self.run(req)
                        }
                    });
                });
        }
    }
}
fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([940., 580.])
            .with_min_inner_size([740., 420.]),
        ..Default::default()
    };
    eframe::run_native(
        "RustBoot",
        opts,
        Box::new(|cc| {
            let mut style = (*cc.egui_ctx.style()).clone();
            style.visuals = egui::Visuals::dark();
            style.visuals.panel_fill = Color32::from_rgb(18, 24, 34);
            style.visuals.selection.bg_fill = Color32::from_rgb(26, 90, 81);
            style.spacing.button_padding = egui::vec2(12., 7.);
            cc.egui_ctx.set_style(style);
            Ok(Box::<App>::default())
        }),
    )
}
