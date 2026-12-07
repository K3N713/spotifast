//! The Cuts window: make, edit and play clips. See [`crate::cuts`].

use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};

use crate::app::App;
use crate::cuts::{self, AtEnd};
use crate::model::Action;
use crate::theme::{self, Icon};

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.cuts.open {
        return;
    }
    let palette = app.palette;
    let now = app.now_playing().filter(|now| !now.resuming);
    let mut close = false;
    let frame = Frame::new()
        .fill(palette.overlay)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(theme::RADIUS + 4))
        .inner_margin(Margin::same(20))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 40,
            spread: 0,
            color: palette.shadow,
        });
    egui::Window::new("Cuts")
        .id(egui::Id::new("spotifast-cuts"))
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .frame(frame)
        .default_width(440.0)
        .default_pos(ctx.content_rect().center() - egui::vec2(220.0, 260.0))
        .show(ctx, |ui| {
            ui.set_width(440.0_f32.min((ctx.content_rect().width() - 64.0).max(260.0)));
            let text = |s: &str| RichText::new(s).color(palette.text).size(14.0);
            let dim = |s: &str| RichText::new(s).color(palette.secondary).size(13.0);

            // Header
            ui.horizontal(|ui| {
                theme::text(ui, "Cuts", theme::bold(20.0), palette.text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= theme::icon_button(
                        ui,
                        Icon::X,
                        18.0,
                        palette.secondary,
                        palette.text,
                        "Close",
                    )
                    .clicked();
                });
            });
            ui.label(dim("Play just the best part of a song, wherever it plays."));
            ui.add_space(12.0);

            // Editor
            let form_empty = app.cuts.form.uri.is_empty();
            if let Some(now) = now.as_ref().filter(|now| now.uri != app.cuts.form.uri) {
                let label = if form_empty {
                    format!("Clip the playing song: {}", now.title)
                } else {
                    format!("Switch to the playing song: {}", now.title)
                };
                if ui.button(text(label.as_str())).clicked() {
                    app.cuts.edit(&now.uri, &now.title, &now.subtitle, now.duration_ms);
                }
                ui.add_space(8.0);
            }
            if form_empty {
                ui.label(dim(
                    "Play a song, or right-click any song and choose Set clip.",
                ));
            } else {
                let form_uri = app.cuts.form.uri.clone();
                let playing_this = now.as_ref().filter(|now| now.uri == form_uri);
                ui.label(
                    RichText::new(&app.cuts.form.name)
                        .color(palette.text)
                        .size(16.0)
                        .strong(),
                );
                let mut sub = app.cuts.form.artist.clone();
                if app.cuts.form.dur > 0 {
                    if !sub.is_empty() {
                        sub.push_str(" · ");
                    }
                    sub.push_str(&cuts::fmt(app.cuts.form.dur));
                }
                if !sub.is_empty() {
                    ui.label(dim(sub.as_str()));
                }
                ui.add_space(8.0);
                egui::Grid::new("cuts-times")
                    .num_columns(3)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for (name, which) in [("Start", 0), ("End", 1)] {
                            ui.label(text(name));
                            let field = if which == 0 {
                                &mut app.cuts.form.start
                            } else {
                                &mut app.cuts.form.end
                            };
                            ui.add(
                                egui::TextEdit::singleline(field)
                                    .hint_text(if which == 0 { "0:45" } else { "2:10" })
                                    .desired_width(90.0),
                            );
                            let now_button = ui.add_enabled(
                                playing_this.is_some(),
                                egui::Button::new(text("Now")),
                            );
                            let now_button = if playing_this.is_some() {
                                now_button.on_hover_text("Use where the song is right now")
                            } else {
                                now_button.on_disabled_hover_text("Play this song to use Now")
                            };
                            if now_button.clicked()
                                && let Some(now) = playing_this
                            {
                                *field = cuts::fmt(now.position_ms);
                            }
                            ui.end_row();
                        }
                        ui.label(text("Name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut app.cuts.form.label)
                                .hint_text("optional, e.g. the drop")
                                .desired_width(180.0),
                        );
                        ui.end_row();
                    });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    let exists = app.cuts.clips.contains_key(&form_uri);
                    let save = egui::Button::new(
                        RichText::new(if exists { "Save changes" } else { "Save clip" })
                            .color(palette.on_accent)
                            .size(14.0)
                            .strong(),
                    )
                    .fill(palette.accent);
                    if ui.add(save).clicked() {
                        match app.cuts.save_form() {
                            Ok(clip) => {
                                app.cuts.message = Some((
                                    format!(
                                        "Saved: {} → {}",
                                        cuts::fmt(clip.start),
                                        cuts::fmt(clip.end)
                                    ),
                                    false,
                                ));
                                if playing_this.is_some() {
                                    app.actions.push(Action::Seek(clip.start));
                                }
                            }
                            Err(error) => app.cuts.message = Some((error, true)),
                        }
                    }
                    if ui.button(text("▶ Test")).clicked() {
                        match cuts::parse(&app.cuts.form.start)
                            .or(app.cuts.form.start.trim().is_empty().then_some(0))
                        {
                            Some(start) if playing_this.is_some() => {
                                app.actions.push(Action::Seek(start));
                            }
                            Some(_) => {
                                app.actions.push(Action::PlayUris {
                                    uris: vec![form_uri.clone()],
                                    index: 0,
                                });
                                app.cuts.message = Some((
                                    "Playing it. Save the clip to make it jump to your start."
                                        .into(),
                                    false,
                                ));
                            }
                            None => {
                                app.cuts.message =
                                    Some(("Start should look like 0:45".into(), true));
                            }
                        }
                    }
                    if exists && ui.button(text("Remove clip")).clicked() {
                        app.cuts.remove(&form_uri);
                        app.cuts.message = Some(("Clip removed".into(), false));
                    }
                });
                ui.label(dim(
                    "Tip: while the song plays, press Now on Start when the good bit begins, then Now on End where it should stop.",
                ));
            }
            if let Some((message, error)) = &app.cuts.message {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(message)
                        .size(13.0)
                        .color(if *error { palette.danger } else { palette.accent }),
                );
            }

            ui.add_space(14.0);
            ui.separator();
            ui.add_space(6.0);

            // Settings
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut app.cuts.on, text("Cuts on")).changed() {
                    app.cuts.dirty = true;
                }
                ui.label(dim("At a clip's end:"));
                let before = app.cuts.at_end;
                egui::ComboBox::from_id_salt("cuts-at-end")
                    .selected_text(match app.cuts.at_end {
                        AtEnd::Next => "skip to the next song",
                        AtEnd::Pause => "pause",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.cuts.at_end, AtEnd::Next, "skip to the next song");
                        ui.selectable_value(&mut app.cuts.at_end, AtEnd::Pause, "pause");
                    });
                if app.cuts.at_end != before {
                    app.cuts.dirty = true;
                }
            });

            // The list
            ui.add_space(10.0);
            let all = app.cuts.sorted();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Your clips ({})", all.len()))
                        .color(palette.text)
                        .size(16.0)
                        .strong(),
                );
                if !all.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(text("▶ Play all")).clicked() {
                            app.actions.push(Action::PlayUris {
                                uris: all.iter().map(|c| c.uri.clone()).collect(),
                                index: 0,
                            });
                        }
                        if ui.button(text("Shuffle")).clicked() {
                            app.actions.push(Action::PlayUris {
                                uris: shuffled(all.iter().map(|c| c.uri.clone()).collect()),
                                index: 0,
                            });
                        }
                    });
                }
            });
            if all.is_empty() {
                ui.label(dim("No clips yet."));
            }
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for clip in &all {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let playing = now.as_ref().is_some_and(|now| now.uri == clip.uri);
                            ui.vertical(|ui| {
                                ui.set_max_width(260.0);
                                let mut title = clip.name.clone();
                                if !clip.label.is_empty() {
                                    title.push_str(" · ");
                                    title.push_str(&clip.label);
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(title)
                                            .size(14.0)
                                            .strong()
                                            .color(if playing { palette.accent } else { palette.text }),
                                    )
                                    .truncate(),
                                );
                                let mut detail = String::new();
                                if !clip.artist.is_empty() {
                                    detail.push_str(&clip.artist);
                                    detail.push_str(" · ");
                                }
                                detail.push_str(&format!(
                                    "{} → {} ({})",
                                    cuts::fmt(clip.start),
                                    cuts::fmt(clip.end),
                                    cuts::fmt(clip.end - clip.start)
                                ));
                                ui.add(egui::Label::new(dim(detail.as_str())).truncate());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Delete").clicked() {
                                    app.cuts.remove(&clip.uri);
                                }
                                if ui.small_button("Edit").clicked() {
                                    app.cuts.edit(&clip.uri, &clip.name, &clip.artist, clip.dur);
                                }
                                if ui.small_button("▶").on_hover_text("Play this clip").clicked() {
                                    app.actions.push(Action::PlayUris {
                                        uris: vec![clip.uri.clone()],
                                        index: 0,
                                    });
                                }
                            });
                        });
                    }
                });

            // Backup and import
            ui.add_space(10.0);
            egui::CollapsingHeader::new(text("Back up or import clips"))
                .id_salt("cuts-backup")
                .show(ui, |ui| {
                    ui.label(dim(
                        "Copy your clips to keep a backup or move them to the Cuts web page. Paste clips from the web page or Spicetify below to add them.",
                    ));
                    if ui.button(text("Copy my clips")).clicked() {
                        ui.ctx().copy_text(app.cuts.export());
                        app.cuts.message = Some(("Clips copied".into(), false));
                    }
                    ui.add(
                        egui::TextEdit::multiline(&mut app.cuts.import_text)
                            .hint_text("Paste clips here")
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    if ui.button(text("Import clips")).clicked() {
                        let pasted = std::mem::take(&mut app.cuts.import_text);
                        app.cuts.message = Some(match app.cuts.import(&pasted) {
                            Some(n) => (format!("{n} clip{} imported", if n == 1 { "" } else { "s" }), false),
                            None => {
                                app.cuts.import_text = pasted;
                                ("That text isn't a clip list".into(), true)
                            }
                        });
                    }
                });
        });
    if close || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        app.cuts.open = false;
    }
}

/// A shuffled copy, without a random-number crate.
fn shuffled(mut items: Vec<String>) -> Vec<String> {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15)
        | 1;
    for i in (1..items.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        items.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    items
}
