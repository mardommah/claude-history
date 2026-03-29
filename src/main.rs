use chrono::{Local, TimeZone};
use eframe::egui;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct HistoryEntry {
    display: String,
    timestamp: i64,
    #[serde(default)]
    project: String,
    #[serde(default)]
    session_id: String,
}

#[derive(Clone, Debug)]
struct DialogMessage {
    role: String,
    text: String,
    timestamp: String,
}

struct CategoryInfo {
    name: String,
    count: usize,
    projects: Vec<(String, usize)>,
}

enum ViewMode {
    List,
    Dialog,
}

struct ClaudeHistoryApp {
    entries: Vec<HistoryEntry>,
    filtered: Vec<usize>,
    search_query: String,
    selected_category: String,
    selected_project: String,
    categories: Vec<CategoryInfo>,
    sort_newest_first: bool,
    total_entries: usize,
    selected_entry: Option<usize>,
    page: usize,
    per_page: usize,
    // Dialog
    view_mode: ViewMode,
    dialog_messages: Vec<DialogMessage>,
    dialog_loading_error: Option<String>,
    claude_home: PathBuf,
}

impl ClaudeHistoryApp {
    fn new() -> Self {
        let claude_home = dirs::home_dir()
            .unwrap_or_default()
            .join(".claude");

        let history_path = claude_home.join("history.jsonl");
        let entries = load_history(&history_path);
        let total_entries = entries.len();

        let mut cat_proj_counts: HashMap<String, HashMap<String, usize>> = HashMap::new();
        for entry in &entries {
            let cat = category_for_project(&entry.project);
            let proj = short_project_name(&entry.project);
            *cat_proj_counts
                .entry(cat)
                .or_default()
                .entry(proj)
                .or_insert(0) += 1;
        }

        let mut categories: Vec<CategoryInfo> = cat_proj_counts
            .into_iter()
            .map(|(name, proj_map)| {
                let count: usize = proj_map.values().sum();
                let mut projects: Vec<(String, usize)> = proj_map.into_iter().collect();
                projects.sort_by(|a, b| b.1.cmp(&a.1));
                CategoryInfo { name, count, projects }
            })
            .collect();
        categories.sort_by(|a, b| b.count.cmp(&a.count));

        let mut app = Self {
            entries,
            filtered: Vec::new(),
            search_query: String::new(),
            selected_category: "All".to_string(),
            selected_project: "All".to_string(),
            categories,
            sort_newest_first: true,
            total_entries,
            selected_entry: None,
            page: 0,
            per_page: 50,
            view_mode: ViewMode::List,
            dialog_messages: Vec::new(),
            dialog_loading_error: None,
            claude_home,
        };
        app.apply_filters();
        app
    }

    fn apply_filters(&mut self) {
        let query = self.search_query.to_lowercase();
        self.filtered = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let matches_search =
                    query.is_empty() || e.display.to_lowercase().contains(&query);
                let matches_category = self.selected_category == "All"
                    || category_for_project(&e.project) == self.selected_category;
                let matches_project = self.selected_project == "All"
                    || short_project_name(&e.project) == self.selected_project;
                matches_search && matches_category && matches_project
            })
            .map(|(i, _)| i)
            .collect();

        if self.sort_newest_first {
            self.filtered
                .sort_by(|a, b| self.entries[*b].timestamp.cmp(&self.entries[*a].timestamp));
        } else {
            self.filtered
                .sort_by(|a, b| self.entries[*a].timestamp.cmp(&self.entries[*b].timestamp));
        }

        self.page = 0;
    }

    fn load_dialog(&mut self, entry: &HistoryEntry) {
        self.dialog_messages.clear();
        self.dialog_loading_error = None;

        // Build the project directory name: /home/user/project -> -home-user-project
        let project_dir_name = entry.project.replace('/', "-");

        let session_file = self.claude_home
            .join("projects")
            .join(&project_dir_name)
            .join(format!("{}.jsonl", entry.session_id));

        if !session_file.exists() {
            // Try looking in subdirectories
            let project_dir = self.claude_home.join("projects").join(&project_dir_name);
            if project_dir.exists() {
                // Search for the session file in subdirectories
                let mut found = false;
                if let Ok(read_dir) = fs::read_dir(&project_dir) {
                    for dir_entry in read_dir.flatten() {
                        if dir_entry.path().is_dir() {
                            let candidate = dir_entry.path().join(format!("{}.jsonl", entry.session_id));
                            if candidate.exists() {
                                self.parse_session_file(&candidate);
                                found = true;
                                break;
                            }
                        }
                    }
                }
                if !found {
                    self.dialog_loading_error = Some(format!(
                        "Session file not found:\n{}",
                        session_file.display()
                    ));
                }
            } else {
                self.dialog_loading_error = Some(format!(
                    "Project directory not found:\n{}",
                    project_dir.display()
                ));
            }
        } else {
            self.parse_session_file(&session_file);
        }
    }

    fn parse_session_file(&mut self, path: &PathBuf) {
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                self.dialog_loading_error = Some(format!("Failed to read: {}", e));
                return;
            }
        };

        // First pass: collect all raw messages
        let mut raw_messages: Vec<(String, String, String)> = Vec::new(); // (role, text, timestamp)

        for line in content.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let val: Value = match serde_json::from_str(line) {
                Ok(v) => v,
                Err(_) => continue,
            };

            let msg_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if msg_type != "user" && msg_type != "assistant" {
                continue;
            }

            let timestamp = val
                .get("timestamp")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let message = match val.get("message") {
                Some(m) => m,
                None => continue,
            };

            let role = message
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or(msg_type)
                .to_string();

            // Extract only human-readable text (skip tool_use, tool_result, thinking)
            let text = extract_text_only(message.get("content"));

            if text.is_empty() {
                continue;
            }

            raw_messages.push((role, text, timestamp));
        }

        // Second pass: merge consecutive same-role messages into one bubble
        for (role, text, timestamp) in raw_messages {
            if let Some(last) = self.dialog_messages.last_mut() {
                if last.role == role {
                    // Append to existing message
                    last.text.push_str("\n\n");
                    last.text.push_str(&text);
                    continue;
                }
            }
            self.dialog_messages.push(DialogMessage {
                role,
                text,
                timestamp,
            });
        }

        if self.dialog_messages.is_empty() {
            self.dialog_loading_error =
                Some("No conversation messages found in session.".to_string());
        }
    }
}

/// Extract only human-readable text from message content.
/// Skips tool_use, tool_result, and thinking blocks.
fn extract_text_only(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(arr)) => {
            let mut parts = Vec::new();
            for item in arr {
                if let Some(obj) = item.as_object() {
                    let item_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    if item_type == "text" {
                        if let Some(text) = obj.get("text").and_then(|v| v.as_str()) {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                parts.push(trimmed.to_string());
                            }
                        }
                    }
                }
            }
            parts.join("\n\n")
        }
        _ => String::new(),
    }
}

impl eframe::App for ClaudeHistoryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Top panel
        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.heading("Claude Code History");
                ui.separator();
                ui.label(format!("{} total commands", self.total_entries));
                ui.separator();
                ui.label(format!("{} shown", self.filtered.len()));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match self.view_mode {
                        ViewMode::Dialog => {
                            if ui.button("<< Back to List").clicked() {
                                self.view_mode = ViewMode::List;
                            }
                        }
                        ViewMode::List => {}
                    }
                });
            });
            ui.add_space(4.0);

            if matches!(self.view_mode, ViewMode::List) {
                ui.horizontal(|ui| {
                    ui.label("Search:");
                    let search_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query).desired_width(400.0),
                    );
                    if search_resp.changed() {
                        self.apply_filters();
                    }

                    ui.separator();

                    if ui
                        .button(if self.sort_newest_first {
                            "v Newest first"
                        } else {
                            "^ Oldest first"
                        })
                        .clicked()
                    {
                        self.sort_newest_first = !self.sort_newest_first;
                        self.apply_filters();
                    }
                });
                ui.add_space(4.0);
            }
        });

        match self.view_mode {
            ViewMode::List => self.render_list_view(ctx),
            ViewMode::Dialog => self.render_dialog_view(ctx),
        }
    }
}

impl ClaudeHistoryApp {
    fn render_list_view(&mut self, ctx: &egui::Context) {
        // Bottom panel - pagination
        egui::TopBottomPanel::bottom("bottom_panel").show(ctx, |ui| {
            ui.add_space(4.0);
            let total_pages =
                (self.filtered.len() + self.per_page - 1).max(1) / self.per_page.max(1);
            ui.horizontal(|ui| {
                if ui.button("<< Prev").clicked() && self.page > 0 {
                    self.page -= 1;
                }
                ui.label(format!("Page {} / {}", self.page + 1, total_pages.max(1)));
                if ui.button("Next >>").clicked() && self.page + 1 < total_pages {
                    self.page += 1;
                }
            });
            ui.add_space(4.0);
        });

        // Left panel - categories
        egui::SidePanel::left("category_panel")
            .default_width(240.0)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.heading("Categories");
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let all_selected =
                        self.selected_category == "All" && self.selected_project == "All";
                    if ui
                        .selectable_label(
                            all_selected,
                            egui::RichText::new(format!("All ({})", self.total_entries)).strong(),
                        )
                        .clicked()
                    {
                        self.selected_category = "All".to_string();
                        self.selected_project = "All".to_string();
                        self.apply_filters();
                    }

                    ui.add_space(4.0);

                    let categories_snapshot: Vec<(String, usize, Vec<(String, usize)>)> = self
                        .categories
                        .iter()
                        .map(|c| (c.name.clone(), c.count, c.projects.clone()))
                        .collect();

                    for (cat_name, cat_count, projects) in &categories_snapshot {
                        let cat_selected = &self.selected_category == cat_name;
                        let header_id = ui.make_persistent_id(format!("cat_{}", cat_name));

                        egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(),
                            header_id,
                            cat_selected,
                        )
                        .show_header(ui, |ui| {
                            let label = format!("{} ({})", cat_name, cat_count);
                            if ui
                                .selectable_label(
                                    cat_selected && self.selected_project == "All",
                                    egui::RichText::new(label).strong(),
                                )
                                .clicked()
                            {
                                self.selected_category = cat_name.clone();
                                self.selected_project = "All".to_string();
                                self.apply_filters();
                            }
                        })
                        .body(|ui| {
                            for (proj_name, proj_count) in projects {
                                let proj_selected =
                                    cat_selected && self.selected_project == *proj_name;
                                let label = format!("  {} ({})", proj_name, proj_count);
                                if ui.selectable_label(proj_selected, label).clicked() {
                                    self.selected_category = cat_name.clone();
                                    self.selected_project = proj_name.clone();
                                    self.apply_filters();
                                }
                            }
                        });
                    }
                });
            });

        // Central panel - history list
        egui::CentralPanel::default().show(ctx, |ui| {
            let start = self.page * self.per_page;
            let end = (start + self.per_page).min(self.filtered.len());

            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("history_grid")
                    .num_columns(5)
                    .striped(true)
                    .min_col_width(50.0)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("#").strong());
                        ui.label(egui::RichText::new("Time").strong());
                        ui.label(egui::RichText::new("Category").strong());
                        ui.label(egui::RichText::new("Project").strong());
                        ui.label(egui::RichText::new("Command").strong());
                        ui.end_row();

                        // Collect data to avoid borrow issues
                        let row_data: Vec<(usize, usize, String, String, String, String)> = if start < self.filtered.len() {
                            self.filtered[start..end]
                                .iter()
                                .enumerate()
                                .map(|(row_num, &idx)| {
                                    let entry = &self.entries[idx];
                                    let display_text = if entry.display.len() > 100 {
                                        format!("{}...", &entry.display[..100])
                                    } else {
                                        entry.display.clone()
                                    };
                                    (
                                        start + row_num + 1,
                                        idx,
                                        format_timestamp(entry.timestamp),
                                        category_for_project(&entry.project),
                                        short_project_name(&entry.project),
                                        display_text,
                                    )
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };

                        let mut clicked_idx = None;
                        for (num, idx, time, cat, proj, cmd) in &row_data {
                            if ui
                                .link(format!("{}", num))
                                .on_hover_text("Click to view conversation")
                                .clicked()
                            {
                                clicked_idx = Some(*idx);
                            }
                            ui.label(time);
                            ui.label(cat);
                            ui.label(proj);
                            ui.label(cmd);
                            ui.end_row();
                        }

                        if let Some(idx) = clicked_idx {
                            self.selected_entry = Some(idx);
                            let entry_clone = self.entries[idx].clone();
                            self.load_dialog(&entry_clone);
                            self.view_mode = ViewMode::Dialog;
                        }
                    });
            });
        });
    }

    fn render_dialog_view(&mut self, ctx: &egui::Context) {
        // Left panel - entry info
        egui::SidePanel::left("dialog_info_panel")
            .default_width(280.0)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.heading("Session Info");
                ui.separator();

                if let Some(idx) = self.selected_entry {
                    if let Some(entry) = self.entries.get(idx) {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("Command:").strong());
                        ui.add_space(2.0);
                        egui::ScrollArea::vertical()
                            .id_salt("cmd_scroll")
                            .max_height(150.0)
                            .show(ui, |ui| {
                                ui.label(&entry.display);
                            });
                        ui.add_space(8.0);

                        ui.label(egui::RichText::new("Time:").strong());
                        ui.label(format_timestamp(entry.timestamp));
                        ui.add_space(4.0);

                        ui.label(egui::RichText::new("Category:").strong());
                        ui.label(category_for_project(&entry.project));
                        ui.add_space(4.0);

                        ui.label(egui::RichText::new("Project:").strong());
                        ui.label(&entry.project);
                        ui.add_space(4.0);

                        ui.label(egui::RichText::new("Session:").strong());
                        ui.label(&entry.session_id);
                        ui.add_space(4.0);

                        ui.label(egui::RichText::new("Messages:").strong());
                        ui.label(format!("{}", self.dialog_messages.len()));
                    }
                }
            });

        // Central panel - conversation
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(ref error) = self.dialog_loading_error {
                ui.add_space(20.0);
                ui.label(
                    egui::RichText::new(format!("Could not load conversation:\n{}", error))
                        .color(egui::Color32::from_rgb(200, 80, 80)),
                );
                return;
            }

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Conversation")
                    .strong()
                    .size(16.0),
            );
            ui.separator();

            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    for msg in &self.dialog_messages {
                        let is_user = msg.role == "user";
                        let (bg_color, role_label) = if is_user {
                            (egui::Color32::from_rgb(45, 55, 72), "USER")
                        } else {
                            (egui::Color32::from_rgb(30, 60, 45), "ASSISTANT")
                        };

                        egui::Frame::new()
                            .fill(bg_color)
                            .corner_radius(8.0)
                            .inner_margin(12.0)
                            .outer_margin(egui::Margin::symmetric(4, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let role_color = if is_user {
                                        egui::Color32::from_rgb(130, 180, 255)
                                    } else {
                                        egui::Color32::from_rgb(130, 220, 150)
                                    };
                                    ui.label(
                                        egui::RichText::new(role_label)
                                            .strong()
                                            .color(role_color)
                                            .size(12.0),
                                    );
                                    if !msg.timestamp.is_empty() {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(&msg.timestamp)
                                                        .color(egui::Color32::GRAY)
                                                        .size(10.0),
                                                );
                                            },
                                        );
                                    }
                                });
                                ui.add_space(4.0);

                                // Truncate very long messages for display performance
                                let display_text = if msg.text.len() > 3000 {
                                    format!("{}...\n\n[truncated - {} chars total]", &msg.text[..3000], msg.text.len())
                                } else {
                                    msg.text.clone()
                                };
                                ui.label(
                                    egui::RichText::new(display_text)
                                        .color(egui::Color32::from_rgb(220, 220, 220)),
                                );
                            });

                        ui.add_space(2.0);
                    }
                });
        });
    }
}

fn load_history(path: &PathBuf) -> Vec<HistoryEntry> {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to read history file: {}", e);
            return Vec::new();
        }
    };

    content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<HistoryEntry>(line).ok())
        .collect()
}

fn format_timestamp(ts: i64) -> String {
    let secs = ts / 1000;
    let nsecs = ((ts % 1000) * 1_000_000) as u32;
    match Local.timestamp_opt(secs, nsecs) {
        chrono::LocalResult::Single(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        _ => format!("{}", ts),
    }
}

fn category_for_project(path: &str) -> String {
    if path.is_empty() {
        return "(none)".to_string();
    }
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if let Some(pos) = parts.iter().position(|&p| p == "Documents") {
        if let Some(cat) = parts.get(pos + 1) {
            return cat.to_string();
        }
    }
    if parts.len() >= 2 {
        return parts[1].to_string();
    }
    parts.last().unwrap_or(&"(none)").to_string()
}

fn short_project_name(path: &str) -> String {
    if path.is_empty() {
        return "(none)".to_string();
    }
    let parts: Vec<&str> = path.trim_end_matches('/').rsplit('/').collect();
    match parts.len() {
        0 => "(none)".to_string(),
        1 => parts[0].to_string(),
        _ => format!("{}/{}", parts[1], parts[0]),
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 750.0])
            .with_title("Claude Code History Viewer"),
        ..Default::default()
    };

    eframe::run_native(
        "Claude Code History",
        options,
        Box::new(|_cc| Ok(Box::new(ClaudeHistoryApp::new()))),
    )
}
