use std::{collections::HashMap, path::PathBuf};

use eframe::egui;

use crate::{Formatlas, Tab, workspace_style};

pub(super) struct GroupDialog {
    path: PathBuf,
    name: String,
    first_frame: bool,
}

struct Section<'a> {
    name: Option<&'a str>,
    tabs: Vec<usize>,
}

// A group takes the position of its first member. The backing tabs never move:
// open views, the active index, and pending close requests keep their identity.
fn sections(tabs: &[Tab]) -> Vec<Section<'_>> {
    let mut sections = Vec::new();
    let mut group_positions = HashMap::new();
    for (index, tab) in tabs.iter().enumerate() {
        let name = tab.group.as_deref();
        let position = name.map_or(sections.len(), |name| {
            *group_positions.entry(name).or_insert(sections.len())
        });
        if position == sections.len() {
            sections.push(Section {
                name,
                tabs: Vec::new(),
            });
        }
        sections[position].tabs.push(index);
    }
    sections
}

enum TabAction {
    Select(usize),
    Close(usize),
    NewGroup(usize),
    SetGroup(usize, Option<String>),
}

impl Formatlas {
    pub(super) fn tab_order(&self) -> Vec<usize> {
        sections(&self.tabs)
            .into_iter()
            .flat_map(|section| section.tabs)
            .collect()
    }

    pub(super) fn step_tab(&mut self, forward: bool) {
        let order = self.tab_order();
        let position = order.iter().position(|&i| i == self.active).unwrap();
        let step = if forward { 1 } else { order.len() - 1 };
        self.active = order[(position + step) % order.len()];
    }

    pub(super) fn show_tabs(&mut self, ui: &mut egui::Ui) {
        let mut action = None;
        let sections = sections(&self.tabs);
        let groups: Vec<_> = sections.iter().filter_map(|section| section.name).collect();
        ui.horizontal(|ui| {
            if ui
                .button("New tab group…")
                .on_hover_text(
                    "Create a group with the active tab. Right-click any tab to group it.",
                )
                .clicked()
            {
                action = Some(TabAction::NewGroup(self.active));
            }
            egui::ScrollArea::horizontal()
                .id_salt("tabs")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for section in &sections {
                            let mut show_members = |ui: &mut egui::Ui| {
                                for &index in &section.tabs {
                                    if let Some(selected) = show_tab(
                                        ui,
                                        &self.tabs[index],
                                        index,
                                        index == self.active,
                                        &groups,
                                    ) {
                                        action = Some(selected);
                                    }
                                }
                            };
                            if let Some(name) = section.name {
                                let accent = ui.visuals().hyperlink_color;
                                egui::Frame::new()
                                    .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.65)))
                                    .corner_radius(8)
                                    .inner_margin(egui::Margin::symmetric(5, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(name).strong().color(accent),
                                            );
                                            show_members(ui);
                                        });
                                    });
                            } else {
                                show_members(ui);
                            }
                        }
                    });
                });
        });
        match action {
            Some(TabAction::Select(index)) => self.active = index,
            Some(TabAction::Close(index)) => self.request_close_tab(index),
            Some(TabAction::NewGroup(tab)) => {
                self.group_dialog = Some(GroupDialog {
                    path: self.tabs[tab].path.clone(),
                    name: String::new(),
                    first_frame: true,
                });
            }
            Some(TabAction::SetGroup(index, group)) => self.tabs[index].group = group,
            None => {}
        }
    }

    pub(super) fn show_group_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.group_dialog else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("new-tab-group")).show(ctx, |ui| {
            ui.heading("New tab group");
            let field = ui.add(
                egui::TextEdit::singleline(&mut dialog.name)
                    .char_limit(60)
                    .hint_text("Group name"),
            );
            if std::mem::take(&mut dialog.first_frame) {
                field.request_focus();
            }
            let name = dialog.name.trim();
            let duplicate = self
                .tabs
                .iter()
                .any(|tab| tab.group.as_deref() == Some(name));
            if duplicate {
                ui.label("A group with this name already exists.");
            }
            let valid = !name.is_empty() && !duplicate;
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel").clicked();
                let create = ui
                    .add_enabled(valid, egui::Button::new("Create group"))
                    .clicked();
                (
                    cancel,
                    (create || (valid && enter)).then(|| name.to_owned()),
                )
            })
            .inner
        });
        let dismiss = modal.inner.0 || modal.should_close();
        if let Some(name) = modal.inner.1 {
            if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == dialog.path) {
                tab.group = Some(name);
            }
            self.group_dialog = None;
        } else if dismiss {
            self.group_dialog = None;
        }
    }
}

fn show_tab(
    ui: &mut egui::Ui,
    tab: &Tab,
    index: usize,
    active: bool,
    groups: &[&str],
) -> Option<TabAction> {
    let fill = if active {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    let border = if active {
        ui.visuals().hyperlink_color.gamma_multiply(0.65)
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    let mut action = None;
    ui.scope_builder(egui::UiBuilder::new().id(("tab", index)), |ui| {
        egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(4, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    workspace_style::tab_dot(ui, &tab.path);
                    let button = ui
                        .add(egui::Button::new(tab.label()).frame(false).selected(active))
                        .on_hover_text(tab.path.display().to_string());
                    if button.clicked() {
                        action = Some(TabAction::Select(index));
                    }
                    button.context_menu(|ui| {
                        let current = tab.group.as_deref();
                        if ui.button("New tab group…").clicked() {
                            action = Some(TabAction::NewGroup(index));
                            ui.close();
                        }
                        if groups.iter().any(|&name| Some(name) != current) {
                            let label = if current.is_some() {
                                "Move to group"
                            } else {
                                "Add to group"
                            };
                            ui.menu_button(label, |ui| {
                                for &name in groups.iter().filter(|&&name| Some(name) != current) {
                                    if ui.button(name).clicked() {
                                        action =
                                            Some(TabAction::SetGroup(index, Some(name.to_owned())));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        if current.is_some() && ui.button("Remove from group").clicked() {
                            action = Some(TabAction::SetGroup(index, None));
                            ui.close();
                        }
                    });
                    if ui
                        .add(egui::Button::new("×").frame(false).small())
                        .on_hover_text("Close tab")
                        .clicked()
                    {
                        action = Some(TabAction::Close(index));
                    }
                });
            });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_keep_the_order_of_first_occurrence() {
        let tabs: Vec<_> = [Some("CAD"), None, Some("Notes"), Some("CAD"), Some("Notes")]
            .into_iter()
            .enumerate()
            .map(|(i, group)| Tab {
                path: PathBuf::from(i.to_string()),
                view: crate::View::Error(String::new()),
                group: group.map(str::to_owned),
            })
            .collect();
        let groups: Vec<_> = sections(&tabs)
            .into_iter()
            .map(|s| (s.name, s.tabs))
            .collect();
        assert_eq!(
            groups,
            [
                (Some("CAD"), vec![0, 3]),
                (None, vec![1]),
                (Some("Notes"), vec![2, 4])
            ]
        );
    }
}
