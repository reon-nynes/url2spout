use super::*;
use crate::project::rebase_source;

pub(super) enum PendingAction {
    New,
    Open(PreparedProject, PathBuf),
    Import(PreparedProject, PathBuf),
    Quit,
}

impl PendingAction {
    fn candidate(&self) -> Option<&PreparedProject> {
        match self {
            Self::Open(p, _) | Self::Import(p, _) => Some(p),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prompt {
    Missing,
    Draft,
    Unsaved,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Continue,
    Return,
    Save,
    Discard,
    Cancel,
}

enum DraftEditor {
    Add,
    Properties(u64),
}

enum Next {
    Wait,
    Execute,
    SaveFirst,
    EditDraft,
}

pub(super) struct ProjectSession {
    pub(super) path: Option<PathBuf>,
    pub(super) doc: ProjectDoc,
    saved: ProjectDoc,
    revision: Option<u64>,
    import_origin: Option<PathBuf>,
    pub(super) key: WorkspaceKey,
    pub(super) active: bool,
    pub(super) missing: BTreeMap<String, PathBuf>,
    pub(super) pending: Option<PendingAction>,
    pub(super) prompt: Option<Prompt>,
    focus_unsaved_save: bool,
}

impl ProjectSession {
    pub(super) fn active(doc: ProjectDoc, path: Option<PathBuf>) -> Self {
        let key = path
            .as_deref()
            .and_then(|p| WorkspaceKey::for_path(p).ok())
            .unwrap_or_else(WorkspaceKey::temporary);
        Self {
            path,
            saved: doc.clone(),
            revision: None,
            import_origin: None,
            doc,
            key,
            active: true,
            missing: BTreeMap::new(),
            pending: None,
            prompt: None,
            focus_unsaved_save: false,
        }
    }
    pub(super) fn home() -> Self {
        let mut s = Self::active(
            ProjectDoc::new_in(Config::path().parent().unwrap()).expect("absolute profile path"),
            None,
        );
        s.active = false;
        s
    }
    fn request_action(&mut self, action: PendingAction, has_draft: bool) -> Next {
        if self.pending.is_some() {
            return Next::Wait;
        }
        let missing = action
            .candidate()
            .is_some_and(|p| !p.missing_assets.is_empty());
        self.pending = Some(action);
        if missing {
            self.prompt = Some(Prompt::Missing);
            Next::Wait
        } else {
            self.confirm_drafts(has_draft)
        }
    }

    fn confirm_drafts(&mut self, has_draft: bool) -> Next {
        if has_draft {
            self.prompt = Some(Prompt::Draft);
            Next::Wait
        } else {
            self.confirm_applied()
        }
    }

    fn confirm_applied(&mut self) -> Next {
        if self.is_dirty() {
            self.prompt = Some(Prompt::Unsaved);
            self.focus_unsaved_save = true;
            Next::Wait
        } else {
            Next::Execute
        }
    }

    fn cancel_action(&mut self) {
        self.pending = None;
        self.prompt = None;
    }

    fn resolve_prompt(&mut self, choice: Choice, has_draft: bool) -> Next {
        match (self.prompt, choice) {
            (_, Choice::Cancel) => {
                self.cancel_action();
                Next::Wait
            }
            (Some(Prompt::Draft), Choice::Return) => {
                self.cancel_action();
                Next::EditDraft
            }
            (Some(Prompt::Missing), Choice::Continue) => self.confirm_drafts(has_draft),
            (Some(Prompt::Draft), Choice::Discard) => self.confirm_applied(),
            (Some(Prompt::Unsaved), Choice::Discard) => Next::Execute,
            (Some(Prompt::Unsaved), Choice::Save) => Next::SaveFirst,
            _ => Next::Wait,
        }
    }

    pub(super) fn is_dirty(&self) -> bool {
        self.active && !self.doc.same_content_as(&self.saved)
    }
}

impl App {
    fn dirty_draft(&self) -> Option<DraftEditor> {
        if self.adding && !self.new_address.is_empty() {
            return Some(DraftEditor::Add);
        }
        self.session
            .doc
            .sources
            .iter()
            .find(|s| self.drafts.get(&s.id).is_some_and(|d| d != *s))
            .map(|s| DraftEditor::Properties(s.id))
    }

    pub(super) fn open_selection(
        &mut self,
        path: Option<PathBuf>,
        legacy: bool,
        ctx: &egui::Context,
    ) {
        let Some(path) = path else { return };
        let candidate = if legacy {
            ProjectStore::import_legacy(&path)
        } else {
            ProjectStore::read(&path)
        };
        match candidate {
            Ok(p) => self.request_action(
                if legacy {
                    PendingAction::Import(p, path)
                } else {
                    PendingAction::Open(p, path)
                },
                ctx,
            ),
            Err(e) => self.notice = format!("{} — {e}", path.display()),
        }
    }
    pub(super) fn request_tray_quit(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.request_action(PendingAction::Quit, ctx);
    }
    pub(super) fn request_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        if !self.quitting {
            self.release_input();
            self.cancel_resize();
            let next = self
                .session
                .request_action(action, self.dirty_draft().is_some());
            self.advance_project_action(next, ctx);
        }
    }
    fn resolve_prompt(&mut self, choice: Choice, ctx: &egui::Context) {
        let next = self
            .session
            .resolve_prompt(choice, self.dirty_draft().is_some());
        self.advance_project_action(next, ctx);
    }
    fn advance_project_action(&mut self, next: Next, ctx: &egui::Context) {
        match next {
            Next::Wait => {}
            Next::Execute => self.complete_action(ctx),
            Next::SaveFirst => {
                let path = self.save_destination(false);
                self.finish_prompt_save(path, ctx);
            }
            Next::EditDraft => match self.dirty_draft() {
                Some(DraftEditor::Add) => {
                    self.properties = false;
                    self.settings = false;
                    self.adding = true;
                }
                Some(DraftEditor::Properties(id)) => {
                    self.adding = false;
                    self.settings = false;
                    self.select(Some(id));
                    self.properties = true;
                }
                None => {}
            },
        }
    }
    fn finish_prompt_save(&mut self, path: Option<PathBuf>, ctx: &egui::Context) {
        let Some(path) = path else {
            self.session.cancel_action();
            return;
        };
        match self.save_to(&path) {
            Ok(()) => {
                // Saving may overwrite the very file that was prepared before prompting.
                if let Some(PendingAction::Open(candidate, target)) = &mut self.session.pending {
                    if WorkspaceKey::for_path(target).as_ref() == Ok(&self.session.key) {
                        match ProjectStore::read(target) {
                            Ok(updated) => *candidate = updated,
                            Err(error) => {
                                self.notice = error;
                                self.session.cancel_action();
                                return;
                            }
                        }
                    }
                }
                self.complete_action(ctx);
            }
            Err(e) => {
                self.session.cancel_action();
                self.notice = e;
            }
        }
    }
    fn complete_action(&mut self, ctx: &egui::Context) {
        let Some(action) = self.session.pending.take() else {
            return;
        };
        self.session.prompt = None;
        if matches!(action, PendingAction::Quit) {
            self.remember_running();
            self.flush_workspace();
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let missing = action
            .candidate()
            .map(|p| {
                p.missing_assets
                    .iter()
                    .map(|m| (m.source_key.clone(), m.path.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let next = match action {
            PendingAction::New => {
                ProjectDoc::new_unnamed().map(|d| ProjectSession::active(d, None))
            }
            PendingAction::Open(p, path) => {
                let mut session = ProjectSession::active(p.doc, Some(path));
                session.revision = p.revision;
                Ok(session)
            }
            PendingAction::Import(p, origin) => ProjectDoc::new_in(p.doc.base_dir()).map(|empty| {
                let mut session = ProjectSession::active(empty, None);
                session.doc = p.doc;
                session.import_origin = Some(origin);
                session
            }),
            PendingAction::Quit => unreachable!(),
        };
        let next = match next {
            Ok(next) => next,
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        self.release_input();
        self.remember_running();
        self.flush_workspace();
        self.cancel_resize();
        if let Some((id, _)) = self.placed.take() {
            (self.runtime.api.detach_preview)(id);
        }
        for id in self.runtime.active.keys().copied().collect::<Vec<_>>() {
            self.runtime.stop(id);
        }
        self.tool = ToolMode::default();
        self.browser_pointer = false;
        self.session = next;
        self.session.missing = missing;
        self.history = History::default();
        self.drafts.clear();
        self.aspect_locks.clear();
        self.default_aspect_lock = None;
        self.adding = false;
        self.settings = false;
        self.properties = false;
        self.new_address.clear();
        self.select(self.session.doc.sources.first().map(|s| s.id));
        if let Some(w) = &mut self.workspace {
            if let Some(path) = &self.session.path {
                if let Err(e) = w.set_last_project(path) {
                    self.notice = e;
                }
            }
            if self.config.autostart {
                for s in &self.session.doc.sources {
                    if w.last_running(&self.session.key).contains(&s.key) {
                        if let Err(e) = self.runtime.start(s, self.session.doc.transparent) {
                            self.notice = format!("{} — {e}", s.label);
                        }
                    }
                }
            }
        }
        self.flush_workspace();
    }
    fn save_to(&mut self, path: &Path) -> Result<(), String> {
        self.save_to_selected(path, false)
    }
    fn save_to_selected(&mut self, path: &Path, explicit_save_as: bool) -> Result<(), String> {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let key = WorkspaceKey::for_path(&path)?;
        // Also protect the origin of an import waiting for the current project to save.
        let pending_origin = match &self.session.pending {
            Some(PendingAction::Import(_, origin)) => Some(origin),
            _ => None,
        };
        let protected = [
            Some(self.file.clone()),
            Some(self.file.with_file_name("workspace.lock")),
            Some(
                self.file
                    .with_file_name(crate::workspace_state::SESSION_FILE),
            ),
            Some(self.file.with_file_name(crate::workspace_state::VIEWS_FILE)),
            self.session.import_origin.clone(),
            pending_origin.cloned(),
        ];
        for reserved in protected.into_iter().flatten() {
            // For a reserved file that does not exist yet, canonicalization alone
            // cannot recover its case on Windows.
            let same_name = cfg!(windows)
                && path
                    .file_name()
                    .zip(reserved.file_name())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
            let same_parent = same_name
                && WorkspaceKey::for_path(path.parent().ok_or("Missing project directory")?)?
                    == WorkspaceKey::for_path(
                        reserved.parent().ok_or("Missing settings directory")?,
                    )?;
            if same_parent || key == WorkspaceKey::for_path(&reserved)? {
                return Err(self.config.language.t(
                    "Choose another project file to preserve the settings or imported configuration.",
                    "请选择其他工程文件，以保留应用设置或导入的旧配置。",
                ).into());
            }
        }
        let to = path.parent().ok_or("Missing project directory")?;
        let from = self.session.doc.base_dir();
        let doc = self.session.doc.rebased_to(to)?;
        let expected = if !explicit_save_as
            && (self.session.path.as_ref() == Some(&path) || key == self.session.key)
        {
            self.session.revision
        } else {
            None
        };
        let revision = ProjectStore::write_checked(&self.session.doc, from, &path, expected)?;
        self.session.revision = Some(revision);
        // Invalid unfinished addresses have no resolved target. Preserve their exact text.
        let rebase = |s: &mut Source| {
            if rebase_source(s, from, to).is_err() {
                s.base_dir = Some(to.to_owned());
            }
        };
        for draft in self.drafts.values_mut() {
            rebase(draft);
        }
        self.history.visit_sources(rebase);
        self.remember_running();
        if let Some(w) = &mut self.workspace {
            w.copy_workspace(&self.session.key, &key);
            if let Err(e) = w.set_last_project(&path) {
                self.notice = e;
            }
        } else if self.session.key != key {
            match self.fallback_views.get(&self.session.key).cloned() {
                Some(views) => {
                    self.fallback_views.insert(key.clone(), views);
                }
                None => {
                    self.fallback_views.remove(&key);
                }
            }
        }
        self.session.key = key;
        self.session.path = Some(path);
        self.session.saved = doc.clone();
        self.session.doc = doc;
        self.flush_workspace();
        Ok(())
    }
    pub(super) fn remember_running(&mut self) {
        if let Some(w) = &mut self.workspace {
            let keys = self
                .session
                .doc
                .sources
                .iter()
                .filter(|s| self.runtime.active.contains_key(&s.id))
                .map(|s| s.key.clone())
                .collect();
            w.set_last_running(&self.session.key, keys);
        }
    }
    pub(super) fn schedule_workspace(&mut self) {
        if let Some(w) = &mut self.workspace {
            w.set_preferences(self.config);
        }
    }
    pub(super) fn flush_workspace(&mut self) {
        self.schedule_workspace();
        if let Some(w) = &mut self.workspace {
            if let Err(e) = w.flush() {
                self.notice = e;
            }
        }
    }
    pub(super) fn check_workspace_flush(&mut self, ctx: &egui::Context) {
        if let Some(next) = self.workspace.as_ref().and_then(WorkspaceState::next_flush) {
            if next <= Instant::now() {
                self.flush_workspace();
            }
            if let Some(next) = self.workspace.as_ref().and_then(WorkspaceState::next_flush) {
                ctx.request_repaint_after(next.saturating_duration_since(Instant::now()));
            }
        }
    }

    fn save_destination(&self, save_as: bool) -> Option<PathBuf> {
        if !save_as && self.session.path.is_some() {
            return self.session.path.clone();
        }
        let mut dialog = rfd::FileDialog::new().add_filter("url2spout", &["url2spout"]);
        if let Some(path) = &self.session.path {
            if let Some(parent) = path.parent() {
                dialog = dialog.set_directory(parent);
            }
            if let Some(name) = path.file_name() {
                dialog = dialog.set_file_name(name.to_string_lossy());
            }
        } else {
            dialog = dialog.set_file_name("project.url2spout");
        }
        dialog.save_file()
    }
    fn choose_open(&mut self, ctx: &egui::Context) {
        let path = rfd::FileDialog::new()
            .add_filter("url2spout", &["url2spout"])
            .pick_file();
        self.open_selection(path, false, ctx);
    }
    pub(super) fn project_tools(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use super::chrome::{project_toolbar, ProjectCommand::*};
        let command = ui
            .add_enabled_ui(self.session.pending.is_none(), |ui| {
                project_toolbar(ui, &self.chrome, self.config.language, self.session.active)
            })
            .inner;
        match command {
            Some(New) => self.request_action(PendingAction::New, ctx),
            Some(Open) => self.choose_open(ctx),
            Some(Save | SaveAs) => {
                if let Some(path) = self.save_destination(matches!(command, Some(SaveAs))) {
                    if let Err(e) = self.save_to_selected(&path, matches!(command, Some(SaveAs))) {
                        self.notice = e;
                    }
                }
            }
            None => {}
        }
    }
    pub(super) fn home(&mut self, ctx: &egui::Context) {
        let l = self.config.language;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(l.t("Projects", "工程"));
            if ui.button(l.t("New project", "新建工程")).clicked() {
                self.request_action(PendingAction::New, ctx);
            }
            if ui.button(l.t("Open project…", "打开工程…")).clicked() {
                self.choose_open(ctx);
            }
            self.import_button(ui, ctx);
        });
    }
    pub(super) fn import_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let l = self.config.language;
        if ui
            .button(l.t("Import legacy sources…", "导入旧版来源…"))
            .action_hint(l.t(
                "Choose a legacy sources JSON file to import.",
                "选择要导入的旧版来源 JSON 文件。",
            ))
            .clicked()
        {
            let path = rfd::FileDialog::new()
                .set_directory(self.file.parent().unwrap())
                .add_filter("JSON", &["json"])
                .pick_file();
            self.open_selection(path, true, ctx);
        }
    }
    pub(super) fn project_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.session.prompt else {
            return;
        };
        let l = self.config.language;
        let mut open = true;
        let mut choice = None;
        egui::Window::new(l.t("Project", "工程"))
            .id("project-prompt".into())
            .title_bar(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .show(ctx, |ui| {
                open = !super::chrome::window_heading(ui, &self.chrome, l, l.t("Project", "工程"));
                match prompt {
                    Prompt::Missing => {
                        ui.label(l.t(
                            "These sources have missing HTML files. Continue opening the project?",
                            "以下来源的 HTML 文件缺失。继续打开工程？",
                        ));
                        if let Some(p) = self.session.pending.as_ref().and_then(PendingAction::candidate) {
                            egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                                for m in &p.missing_assets {
                                    ui.label(format!("{} — {}", m.label, m.path.display()));
                                }
                            });
                        }
                        if ui.button(l.t("Continue", "继续")).clicked() {
                            choice = Some(Choice::Continue);
                        }
                    }
                    Prompt::Draft => {
                        ui.label(l.t(
                            "Unfinished source edits will be lost if you leave. Continue without applying them?",
                            "离开后将丢失尚未提交的来源编辑。要放弃这些草稿并继续吗？",
                        ));
                        let back = match self.dirty_draft() {
                            Some(DraftEditor::Add) => l.t("Return to Add source", "返回添加来源"),
                            _ => l.t("Return to properties", "返回属性"),
                        };
                        if ui.button(back).clicked() {
                            choice = Some(Choice::Return);
                        }
                        if ui.button(l.t("Discard drafts and continue", "放弃草稿并继续")).clicked() {
                            choice = Some(Choice::Discard);
                        }
                    }
                    Prompt::Unsaved => {
                        ui.label(l.t("Save applied changes before leaving this project?", "离开工程前保存已应用的更改吗？"));
                        // Lay out in reading order so Tab follows the visual order too.
                        let size = egui::vec2(90., 30.);
                        let row_width = 3. * size.x + 2. * ui.spacing().item_spacing.x;
                        ui.set_min_width(row_width);
                        ui.horizontal(|ui| {
                            let gap = (ui.available_width() - row_width).max(0.);
                            ui.add_space(gap);
                            for (action, label) in [
                                (Choice::Save, l.t("Save", "保存")),
                                (Choice::Discard, l.t("Don't Save", "不保存")),
                                (Choice::Cancel, l.t("Cancel", "取消")),
                            ] {
                                let hint = match action {
                                    Choice::Save => l.t("Save the project, then continue.", "保存工程后继续。"),
                                    Choice::Discard => l.t("Continue without saving the changes.", "放弃未保存的更改并继续。"),
                                    _ => l.t("Cancel and return to the current project.", "取消并返回当前工程。"),
                                };
                                let response = ui.add_sized(size, egui::Button::new(label)).action_hint(hint);
                                if action == Choice::Save && std::mem::take(&mut self.session.focus_unsaved_save) {
                                    response.request_focus();
                                }
                                if response.clicked() {
                                    response.surrender_focus();
                                    choice = Some(action);
                                }
                            }
                        });
                    }
                }
                if prompt != Prompt::Unsaved && ui.button(l.t("Cancel", "取消")).clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            choice = Some(Choice::Cancel);
        }
        if let Some(choice) = choice {
            self.resolve_prompt(choice, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::test_backend::{Event, EVENTS};

    #[test]
    fn final_review_unrelated_legacy_json_preserves_clean_live_sender_and_history() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        let project = dir.path().join("current.url2spout");
        app.save_to(&project).unwrap();
        app.change_playback(1, Playback::Playing);
        assert!(!app.session.is_dirty() && app.history.peek(Direction::Undo).is_some());
        let unrelated = dir.path().join("other.json");
        for bytes in [
            r#"{"unrelated":1}"#,
            r#"{"version":1,"views":{}}"#,
            r#"{"sources":null}"#,
        ] {
            std::fs::write(&unrelated, bytes).unwrap();
            EVENTS.with_borrow_mut(Vec::clear);
            app.open_selection(Some(unrelated.clone()), true, &ctx);
            assert_eq!(app.session.path.as_ref(), Some(&project));
            assert_eq!(app.playback(1), Playback::Playing);
            assert!(app.history.peek(Direction::Undo).is_some());
            assert!(app.session.pending.is_none() && !app.session.is_dirty());
            assert!(!app.notice.is_empty());
            EVENTS.with_borrow(|events| assert!(events.is_empty()));
        }
        std::fs::write(&unrelated, r#"{"sources":[]}"#).unwrap();
        app.open_selection(Some(unrelated), true, &ctx);
        assert!(app.session.active && app.session.path.is_none());
        assert!(app.session.doc.sources.is_empty() && app.runtime.active.is_empty());
        assert!(app.history.peek(Direction::Undo).is_none());
    }

    #[test]
    fn startup_creates_a_clean_unnamed_project_and_keeps_a_missing_recent_path_intact() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        app.start_project(None, &ctx);
        assert!(app.session.active && app.session.doc.sources.is_empty());
        assert!(app.session.path.is_none() && !app.session.is_dirty());
        assert!(app.session.pending.is_none());
        let missing = dir.path().join("missing.url2spout");
        app.start_project(Some(missing.clone()), &ctx);
        assert!(app.session.active && app.session.doc.sources.is_empty());
        assert!(app.session.path.is_none() && !app.session.is_dirty());
        assert!(app.session.pending.is_none() && !missing.exists());
        assert!(app.notice.contains("missing.url2spout"));
    }

    #[test]
    fn final_review_home_settings_only_shows_global_controls_until_new_project() {
        let (mut app, _dir) = super::super::history_tests::fixture();
        app.session = ProjectSession::home();
        app.config.language = Language::English;
        let ctx = egui::Context::default();
        fn labels(app: &mut App, ctx: &egui::Context) -> String {
            app.settings = true;
            let render = |app: &mut App| ctx.run(egui::RawInput::default(), |ctx| app.dialogs(ctx));
            let _ = render(app);
            render(app)
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
        let home = labels(&mut app, &ctx);
        assert!(home.contains("Dark theme"), "{home}");
        assert!(!home.contains("Force transparent page background"));
        assert!(!home.contains("New-source defaults"));
        app.request_action(PendingAction::New, &ctx);
        assert!(app.session.active && !app.session.is_dirty());
        let project = labels(&mut app, &ctx);
        assert!(project.contains("Force transparent page background"));
        assert!(project.contains("New-source defaults"));
    }

    #[test]
    fn review_pending_add_address_survives_new_open_and_both_quit_paths() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        let file = dir.path().join("other.url2spout");
        ProjectStore::write(&app.session.doc, app.session.doc.base_dir(), &file).unwrap();
        app.change_playback(1, Playback::Playing);
        EVENTS.with_borrow_mut(Vec::clear);
        app.adding = true;
        app.new_address = "https://unfinished.example".into();
        for action in 0..4 {
            match action {
                0 => app.request_action(PendingAction::New, &ctx),
                1 => app.open_selection(Some(file.clone()), false, &ctx),
                2 => app.quit(&ctx),
                _ => {
                    app.hidden = true;
                    app.request_tray_quit(&ctx);
                }
            }
            assert_eq!(app.session.prompt, Some(Prompt::Draft));
            app.resolve_prompt(Choice::Return, &ctx);
            assert!(app.adding && !app.properties && !app.quitting && !app.hidden);
            assert_eq!(app.new_address, "https://unfinished.example");
            assert!(app.session.pending.is_none());
            EVENTS.with_borrow(|e| assert!(e.is_empty()));
        }
    }

    #[test]
    fn review_saving_cannot_overwrite_import_origin_even_after_save_as() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let legacy = dir.path().join("my-backup.json");
        let mut old = Config::default();
        old.add("https://backup.example", old.defaults);
        old.save(&legacy).unwrap();
        let bytes = std::fs::read(&legacy).unwrap();
        app.open_selection(Some(legacy.clone()), true, &egui::Context::default());
        app.save_to(&dir.path().join("import.url2spout")).unwrap();
        assert!(app.save_to(&legacy).is_err());
        assert_eq!(std::fs::read(legacy).unwrap(), bytes);
        assert_eq!(app.session.path, Some(dir.path().join("import.url2spout")));
    }

    #[test]
    fn review_reserved_profile_files_remain_unchanged_after_attempted_project_save() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let project = dir.path().join("A.url2spout");
        app.save_to(&project).unwrap();
        for file in [
            "workspace-session.json",
            "workspace-views.json",
            "sources.json",
        ] {
            let path = dir.path().join(file);
            if !path.exists() {
                std::fs::write(&path, "original").unwrap();
            }
            let bytes = std::fs::read(&path).unwrap();
            assert!(app.save_to(&path).is_err(), "{file} was overwritten");
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert_eq!(app.session.path.as_ref(), Some(&project));
        }
    }

    #[test]
    fn review_undo_and_redo_repair_a_stopped_missing_source_without_native_work() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        let path = dir.path().join("project.url2spout");
        let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
        doc.add("./gone.html", doc.defaults);
        let key = doc.sources[0].key.clone();
        ProjectStore::write(&doc, doc.base_dir(), &path).unwrap();
        app.open_selection(Some(path), false, &ctx);
        app.resolve_prompt(Choice::Continue, &ctx);
        app.drafts.get_mut(&1).unwrap().address = "https://replacement.example".into();
        app.apply();
        assert!(app.session.missing.is_empty() && app.session.is_dirty());
        app.replay(Direction::Undo).unwrap();
        assert!(app.session.missing.contains_key(&key) && !app.session.is_dirty());
        assert_eq!(app.drafts[&1].address, "./gone.html");
        app.replay(Direction::Redo).unwrap();
        assert!(app.session.missing.is_empty() && app.session.is_dirty());
        EVENTS.with_borrow(|e| assert!(e.is_empty()));
    }

    #[test]
    fn applied_edits_never_autosave_legacy_file() {
        let (mut app, dir) = super::super::history_tests::fixture();
        app.drafts.get_mut(&1).unwrap().css = "body{color:red}".into();
        app.apply();
        assert!(!dir.path().join("sources.json").exists());
    }

    #[test]
    fn canceled_and_failed_switches_keep_old_stream_drafts_and_history() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        let path_a = dir.path().join("A.json");
        app.save_to(&path_a).unwrap();
        app.change_playback(1, Playback::Playing);
        app.drafts.get_mut(&1).unwrap().css = "applied".into();
        app.apply();
        app.drafts.get_mut(&1).unwrap().css = "draft".into();
        EVENTS.with_borrow_mut(Vec::clear);
        let path_b = dir.path().join("B.json");
        let mut b = ProjectDoc::new_in(dir.path()).unwrap();
        b.add("./missing.html", b.defaults);
        b.add("https://live.example", b.defaults);
        ProjectStore::write(&b, b.base_dir(), &path_b).unwrap();
        let key = WorkspaceKey::for_path(&path_b).unwrap();
        app.workspace
            .as_mut()
            .unwrap()
            .set_last_running(&key, vec![b.sources[1].key.clone()]);
        for cancel_at in 0..5 {
            app.open_selection(None, false, &ctx);
            app.open_selection(Some(path_b.clone()), false, &ctx);
            assert_eq!(app.session.prompt, Some(Prompt::Missing));
            if cancel_at > 0 {
                app.resolve_prompt(Choice::Continue, &ctx);
            }
            if cancel_at > 1 {
                app.resolve_prompt(Choice::Discard, &ctx);
            }
            match cancel_at {
                3 => app.finish_prompt_save(None, &ctx),
                4 => app.finish_prompt_save(Some(dir.path().to_owned()), &ctx),
                _ => app.resolve_prompt(Choice::Cancel, &ctx),
            }
            assert!(app.session.prompt.is_none());
            assert_eq!(app.session.path.as_ref(), Some(&path_a));
            assert_eq!(app.drafts[&1].css, "draft");
            assert!(app.history.peek(Direction::Undo).is_some());
            assert!(app.session.is_dirty());
            EVENTS.with_borrow(|e| assert!(e.is_empty()));
        }
        app.config.autostart = true;
        app.open_selection(Some(path_b.clone()), false, &ctx);
        app.resolve_prompt(Choice::Continue, &ctx);
        app.resolve_prompt(Choice::Discard, &ctx);
        app.resolve_prompt(Choice::Discard, &ctx);
        assert_eq!(app.session.path, Some(path_b));
        assert!(app.history.peek(Direction::Undo).is_none());
        assert_eq!(app.session.missing.len(), 1);
        assert!(app.session.missing.contains_key(&b.sources[0].key));
        app.drafts.get_mut(&1).unwrap().address = "https://replacement.example".into();
        app.apply();
        assert!(app.session.missing.is_empty());
        EVENTS.with_borrow(|e| assert_eq!(e, &[Event::Close(1), Event::Open(2)]));
    }

    #[test]
    fn invalid_open_and_failed_quit_save_keep_the_named_project_running() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        let path = dir.path().join("A.url2spout");
        app.save_to(&path).unwrap();
        app.change_playback(1, Playback::Playing);
        app.drafts.get_mut(&1).unwrap().css = "changed".into();
        app.apply();
        let old_bytes = std::fs::read(&path).unwrap();
        EVENTS.with_borrow_mut(Vec::clear);
        let broken = dir.path().join("broken.url2spout");
        std::fs::write(&broken, "{").unwrap();
        app.open_selection(Some(broken), false, &ctx);
        assert!(!app.notice.is_empty());
        assert!(app.session.pending.is_none());
        assert!(app.save_to(dir.path()).is_err());
        app.request_tray_quit(&ctx);
        app.request_tray_quit(&ctx);
        assert_eq!(app.session.prompt, Some(Prompt::Unsaved));
        app.finish_prompt_save(Some(dir.path().to_owned()), &ctx);
        assert!(app.session.pending.is_none());
        assert!(!app.quitting && app.session.is_dirty());
        assert_eq!(app.session.path.as_ref(), Some(&path));
        assert_eq!(std::fs::read(path).unwrap(), old_bytes);
        assert!(app.history.peek(Direction::Undo).is_some());
        EVENTS.with_borrow(|e| assert!(e.is_empty()));
    }

    #[test]
    fn home_and_legacy_import_do_not_create_or_replace_a_project_file() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        app.session = ProjectSession::home();
        app.drafts.clear();
        app.select(None);
        let absent = dir.path().join("moved.url2spout");
        app.open_selection(Some(absent.clone()), false, &ctx);
        assert!(!app.session.active && !absent.exists());
        let mut legacy = Config::default();
        legacy.add("https://old.example", legacy.defaults);
        legacy.language = Language::Chinese;
        legacy.save(&app.file).unwrap();
        let bytes = std::fs::read(&app.file).unwrap();
        app.config.language = Language::English;
        app.open_selection(Some(app.file.clone()), true, &ctx);
        assert!(app.session.active && app.session.path.is_none() && app.session.is_dirty());
        assert_eq!(app.session.doc.sources[0].address, "https://old.example");
        assert!(app.config.language == Language::English);
        assert!(app.save_to(&app.file.clone()).is_err());
        assert_eq!(std::fs::read(&app.file).unwrap(), bytes);
        app.request_action(PendingAction::New, &ctx);
        app.resolve_prompt(Choice::Discard, &ctx);
        assert!(app.session.doc.sources.is_empty() && app.session.path.is_none());
        assert!(!app.session.is_dirty());
    }

    #[test]
    fn stale_save_preserves_external_edit_and_live_sender() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let path = dir.path().join("project.url2spout");
        app.save_to(&path).unwrap();
        app.open_selection(Some(path.clone()), false, &egui::Context::default());
        app.change_playback(1, Playback::Playing);
        let mut other = ProjectStore::read(&path).unwrap().doc;
        other.add("https://other.example", other.defaults);
        ProjectStore::write(&other, other.base_dir(), &path).unwrap();
        app.drafts.get_mut(&1).unwrap().label = "my edit".into();
        app.apply();
        let bytes = std::fs::read(&path).unwrap();
        assert!(app.save_to(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(app.session.is_dirty());
        assert_eq!(app.playback(1), Playback::Playing);
        app.save_to(&dir.path().join("copy.url2spout")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn reopening_same_project_after_save_uses_the_updated_file() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let path = dir.path().join("live.url2spout");
        let ctx = egui::Context::default();
        app.save_to(&path).unwrap();
        app.drafts.get_mut(&1).unwrap().css = "applied".into();
        app.apply();
        app.open_selection(Some(path), false, &ctx);
        app.resolve_prompt(Choice::Save, &ctx);
        assert_eq!(app.session.doc.sources[0].css, "applied");
        assert!(!app.session.is_dirty());
    }

    #[test]
    fn output_tools_first_save_and_save_as_fork_views_without_workspace_storage() {
        let (mut app, dir) = crate::ui::history_tests::fixture();
        app.workspace = None;
        let source = app.session.doc.sources[0].clone();
        let pose = ViewPose {
            center_uv: [0.3, 0.8],
            zoom_over_fit: 2.,
        };
        let first = dir.path().join("A.url2spout");
        app.navigate(&source, pose);
        app.save_to(&first).unwrap();
        assert_eq!(app.pose(&source), pose);
        let copy = dir.path().join("B.url2spout");
        app.save_to(&copy).unwrap();
        assert_eq!(app.pose(&source), pose);
        app.navigate(&source, ViewPose::default());
        app.open_selection(Some(first), false, &egui::Context::default());
        assert_eq!(app.pose(&source), pose);
    }

    #[test]
    fn save_as_keeps_local_draft_and_history_targets() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let file = dir.path().join("old.html");
        std::fs::write(&file, "test").unwrap();
        let path = dir.path().join("A.url2spout");
        app.drafts.get_mut(&1).unwrap().address = "./old.html".into();
        app.apply();
        app.save_to(&path).unwrap();
        app.drafts.get_mut(&1).unwrap().address = "https://applied.example".into();
        app.apply();
        app.drafts.get_mut(&1).unwrap().address = "file:./old.html?x=2#draft".into();
        let draft_target = app.drafts[&1].location().unwrap();
        app.save_to(&dir.path().join("nested/B.url2spout")).unwrap();
        assert_eq!(app.drafts[&1].location().unwrap(), draft_target);
        app.replay(Direction::Undo).unwrap();
        assert_eq!(
            app.session.doc.sources[0].location().unwrap(),
            url::Url::from_file_path(file).unwrap().as_str()
        );
    }

    #[test]
    fn saving_and_undo_leave_only_a_draft_to_confirm_on_quit() {
        let (mut app, dir) = super::super::history_tests::fixture();
        let ctx = egui::Context::default();
        assert!(app.session.path.is_none());
        app.save_to(&dir.path().join("first.json")).unwrap();
        app.drafts.get_mut(&1).unwrap().css = "applied".into();
        app.apply();
        assert!(app.session.is_dirty());
        app.replay(Direction::Undo).unwrap();
        assert!(!app.session.is_dirty());
        app.drafts.get_mut(&1).unwrap().css = "draft".into();
        let dest = dir.path().join("sub/second.json");
        app.save_to(&dest).unwrap();
        assert_eq!(ProjectStore::read(&dest).unwrap().doc.sources[0].css, "");
        assert!(app.history.peek(Direction::Redo).is_some());
        app.hidden = true;
        app.request_tray_quit(&ctx);
        assert!(!app.hidden);
        assert_eq!(app.session.prompt, Some(Prompt::Draft));
        app.resolve_prompt(Choice::Return, &ctx);
        assert_eq!(app.drafts[&1].css, "draft");
        assert!(!app.quitting);
        assert!(app.session.prompt.is_none());
    }
}
