//! Settings › Sync: connecting to Google Drive, what syncs, the person's devices and the earlier
//! versions. What it shows is `sync::runner`'s; its buttons are `Ask`s.

use crate::events::ShellEvent;
use crate::host::DrawerCtx;
use crate::sync::engine::Joining;
use crate::sync::runner::{Ask, View, counted, now_ms};
use drawer_shell::style::palette;
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{accent_button, button, card, divider, glyph, icon_button, info_row, note, page_title, section, setting_row, switch};
use egui::{Align, Layout, RichText, Ui};

#[derive(Default)]
pub struct SyncUi {
    /// "Earlier versions" is open: the copies there are, read once.
    pub(crate) versions: Option<Vec<(u64, String)>>,
    /// Disconnect… was clicked: whether to delete the copy in Drive too.
    pub(crate) leaving: Option<bool>,
}

/// "2 minutes ago".
fn ago(then: u64, now: u64) -> String {
    let minutes = now.saturating_sub(then) / 60_000;
    let of = |n: u64, what: &str| format!("{} ago", counted(n as usize, what));
    match minutes {
        0 => "just now".into(),
        1..60 => of(minutes, "minute"),
        60..1440 => of(minutes / 60, "hour"),
        _ => of(minutes / 1440, "day"),
    }
}

/// "Today, 14:05". Both times are local, in seconds.
fn when(then: i64, now: i64) -> String {
    const DAY: i64 = 24 * 60 * 60;
    let (day, time) = (then.div_euclid(DAY), then.rem_euclid(DAY));
    let date = match now.div_euclid(DAY) - day {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        _ => {
            // Days since 1970 as a date (Howard Hinnant's civil_from_days).
            let z = day + 719_468;
            let of_era = z.rem_euclid(146_097);
            let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
            let of_year = of_era - (365 * year + year / 4 - year / 100);
            let month = (5 * of_year + 2) / 153;
            let names = ["March", "April", "May", "June", "July", "August", "September", "October", "November", "December", "January", "February"];
            format!("{} {}", of_year - (153 * month + 2) / 5 + 1, names[month as usize])
        }
    };
    format!("{date}, {:02}:{:02}", time / 3600, time / 60 % 60)
}

fn local_seconds(ms: u64) -> i64 {
    let utc = (ms / 1000) as i64;
    utc + drawer_win::clock::local_offset(utc)
}

fn first_time(ui: &mut Ui) {
    section(ui, "What syncs");
    card(ui, |ui| {
        info_row(ui, glyph::SYNC, "On all your devices", "Snippets, appearance, the tools' options, and shortcuts between PCs.");
        divider(ui);
        info_row(ui, glyph::HOME, "Only on this PC", "Clipboard history, permissions, Open at login, folders, and which tools are on.");
    });
    note(ui, "Drawer gets a hidden folder of its own in your Google Drive and can't see your other files. The copy there isn't locked with a password, so don't keep passwords in snippets.");
}

/// "MacBook Air synced 2 minutes ago."
pub fn found_line(device: &str, synced: u64) -> String {
    format!("{device} synced {}. This is what happens on this PC:", ago(synced, now_ms()))
}

/// What joining does here.
pub fn joining_card(ui: &mut Ui, joining: &Joining) {
    let snippets = match &joining.replaced[..] {
        _ if joining.here == 0 => format!("{} come to this PC.", counted(joining.synced, "synced snippet")),
        [] => format!("{} synced and {} here become {}.", joining.synced, joining.here, joining.after),
        [one] => format!("{} synced and {} here become {}. {one} is on both with different text, so the synced one is used.", joining.synced, joining.here, joining.after),
        more => format!("{} synced and {} here become {}. {} are on both with different text, so the synced ones are used.", joining.synced, joining.here, joining.after, more.len()),
    };
    card(ui, |ui| {
        info_row(ui, glyph::FONT, "Snippets", &snippets);
        divider(ui);
        info_row(ui, glyph::SLIDERS, "Settings", "The synced ones replace the ones on this PC.");
        divider(ui);
        info_row(ui, glyph::HISTORY, "A copy first", "What's on this PC now is saved, and you can restore it later.");
    });
}

impl SyncUi {
    pub fn show(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        if self.versions.is_some() {
            return self.earlier(ui, app);
        }
        page_title(ui, "Sync");
        let mut ask = None;
        let view = app.tools.sync.view();
        if !matches!(view, View::On { .. } | View::SignIn | View::Found { .. }) {
            ui.label(RichText::new("Keep your snippets and settings the same on all your devices.").color(palette(ui).text_secondary));
        }
        match &view {
            View::CantSync => note(ui, "This copy was built from source without Drawer's registration at Google, so it can't sync."),
            View::Off => {
                card(ui, |ui| {
                    setting_row(ui, Some(glyph::CLOUD), "Google Drive", Some("Your browser opens to sign in. There's nothing to install."), |ui| {
                        if accent_button(ui, None, "Connect…").clicked() {
                            ask = Some(Ask::Connect);
                        }
                    })
                });
                problem(ui, app);
                first_time(ui);
            }
            View::Waiting => {
                card(ui, |ui| {
                    setting_row(ui, Some(glyph::CLOUD), "Finish in your browser", Some("Sign in to Google and choose Allow, then come back here."), |ui| {
                        // From the right.
                        if button(ui, None, "Cancel").clicked() {
                            ask = Some(Ask::Cancel);
                        }
                        if button(ui, None, "Open Again").clicked() {
                            ask = Some(Ask::OpenAgain);
                        }
                    })
                });
                problem(ui, app);
                first_time(ui);
            }
            View::Found { device, synced, joining } => {
                ui.label(semibold("Found your other device", 18.0).color(palette(ui).text));
                ui.label(RichText::new(found_line(device, *synced)).color(palette(ui).text_secondary));
                joining_card(ui, joining);
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if accent_button(ui, None, "Start Syncing").clicked() {
                        ask = Some(Ask::Join);
                    }
                    if button(ui, None, "Cancel").clicked() {
                        ask = Some(Ask::Cancel);
                    }
                });
            }
            View::On { busy } => {
                let title = if *busy { "Syncing…" } else if app.tools.sync.problem.is_some() { "Not in sync" } else { "In sync" };
                let last = app.tools.sync.last();
                let last = if last == 0 { String::new() } else { format!(" Last synced {}.", ago(last, now_ms())) };
                let about = format!("{}.{last}", app.tools.sync.account());
                card(ui, |ui| {
                    setting_row(ui, Some(glyph::CLOUD), title, Some(&about), |ui| {
                        if button(ui, None, "Disconnect…").clicked() {
                            self.leaving = Some(false);
                        }
                        if !*busy && button(ui, None, "Sync Now").clicked() {
                            ask = Some(Ask::Now);
                        }
                    })
                });
                problem(ui, app);
            }
            View::SignIn => {
                card(ui, |ui| {
                    setting_row(ui, Some(glyph::WARNING), "Sign in again to keep syncing", Some("Google needs you to sign in again. Nothing is lost: your changes here sync as soon as you do."), |ui| {
                        if button(ui, None, "Disconnect…").clicked() {
                            self.leaving = Some(false);
                        }
                        if accent_button(ui, None, "Sign In…").clicked() {
                            ask = Some(Ask::Connect);
                        }
                    })
                });
                problem(ui, app);
            }
        }
        if matches!(view, View::On { .. } | View::SignIn) {
            self.leave(ui, matches!(view, View::On { .. }), &mut ask);
            self.connected(ui, app, &mut ask);
            // "2 minutes ago" goes on while the page is open.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
        }
        if let Some(ask) = ask {
            app.events.push(ShellEvent::Sync(ask));
        }
    }

    /// Asks before disconnecting, under the button.
    fn leave(&mut self, ui: &mut Ui, signed_in: bool, ask: &mut Option<Ask>) {
        let Some(delete) = &mut self.leaving else { return };
        let mut done = false;
        card(ui, |ui| {
            setting_row(ui, None, "Disconnect this PC?", Some("Your snippets and settings stay here. Your other devices go on syncing."), |_| {});
            // Deleting needs Google.
            if signed_in {
                divider(ui);
                setting_row(ui, None, "Also delete the copy in Google Drive", Some("Another device that still syncs puts its own back."), |ui| switch(ui, delete, accent()));
            }
            divider(ui);
            setting_row(ui, None, "", None, |ui| {
                if accent_button(ui, None, "Disconnect").clicked() {
                    *ask = Some(Ask::Disconnect { delete: *delete && signed_in });
                    done = true;
                }
                if button(ui, None, "Cancel").clicked() {
                    done = true;
                }
            });
        });
        if done {
            self.leaving = None;
        }
    }

    fn connected(&mut self, ui: &mut Ui, app: &mut DrawerCtx, ask: &mut Option<Ask>) {
        section(ui, "What syncs");
        card(ui, |ui| {
            let library = app.tools.typemark.library();
            let about = format!("{} in {}.", counted(library.all().count(), "snippet"), counted(library.groups.len(), "group"));
            let mut on = app.tools.sync.snippets_on();
            if setting_row(ui, Some(glyph::FONT), "Snippets", Some(&about), |ui| switch(ui, &mut on, accent())) {
                *ask = Some(Ask::Snippets(on));
            }
            divider(ui);
            let mut on = app.tools.sync.settings_on();
            if setting_row(ui, Some(glyph::SLIDERS), "Settings", Some("Appearance and the tools' options, and shortcuts between PCs."), |ui| switch(ui, &mut on, accent())) {
                *ask = Some(Ask::Settings(on));
            }
        });
        section(ui, "Your devices");
        card(ui, |ui| {
            for (i, d) in app.tools.sync.devices().iter().enumerate() {
                if i > 0 {
                    divider(ui);
                }
                let name = if d.here { format!("{} (this PC)", d.name) } else { d.name.clone() };
                let synced = if d.synced == 0 { "Not synced yet".into() } else { format!("Synced {}", ago(d.synced, now_ms())) };
                info_row(ui, if d.mac { glyph::LAPTOP } else { glyph::MONITOR }, &name, &synced);
            }
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            setting_row(ui, Some(glyph::HISTORY), "Earlier versions", Some("Drawer keeps a copy on this PC before sync changes anything."), |ui| {
                if button(ui, None, "Restore…").clicked() {
                    self.versions = Some(app.tools.sync.versions());
                }
            })
        });
        note(ui, "The copy in Google Drive isn't locked with a password, so don't keep passwords in snippets.");
    }

    fn earlier(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        let mut back = false;
        // `page_title`, with the arrow level with it.
        ui.horizontal(|ui| {
            ui.set_min_height(40.0);
            back = icon_button(ui, glyph::BACK, "Back to Sync", true).clicked();
            ui.label(semibold("Earlier versions", 28.0).color(palette(ui).text));
        });
        ui.add_space(8.0);
        let versions = self.versions.clone().unwrap_or_default();
        if versions.is_empty() {
            note(ui, "There are none yet. Drawer keeps a copy here before sync changes anything on this PC.");
        } else {
            let now = local_seconds(now_ms());
            card(ui, |ui| {
                for (i, (at, why)) in versions.iter().enumerate() {
                    if i > 0 {
                        divider(ui);
                    }
                    setting_row(ui, Some(glyph::HISTORY), &when(local_seconds(*at), now), Some(why), |ui| {
                        if button(ui, None, "Restore").clicked() {
                            app.events.push(ShellEvent::Sync(Ask::Restore(*at)));
                            back = true;
                        }
                    });
                }
            });
            note(ui, "Restoring counts as your newest change, so your other devices get it too. Copies are kept for 30 days.");
        }
        if back {
            self.versions = None;
        }
    }
}

fn problem(ui: &mut Ui, app: &DrawerCtx) {
    if let Some(why) = &app.tools.sync.problem {
        ui.label(RichText::new(why).size(12.0).color(palette(ui).warning));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_people_say_them() {
        let minute = 60_000;
        assert_eq!([ago(0, 30_000), ago(0, minute), ago(0, 59 * minute), ago(0, 60 * minute), ago(0, 49 * 60 * minute), ago(9, 0)], ["just now", "1 minute ago", "59 minutes ago", "1 hour ago", "2 days ago", "just now"]);
        let day = 24 * 60 * 60;
        let now = 1_798_329_600 + 15 * 3600; // 27 December 2026, 15:00
        assert_eq!(when(now - 3300, now), "Today, 14:05");
        assert_eq!(when(now - day, now), "Yesterday, 15:00");
        assert_eq!(when(now - 3 * day, now), "24 December, 15:00");
        assert_eq!(when(1_709_164_800, now), "29 February, 00:00");
    }
}
