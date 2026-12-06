use crate::{
    config::{self, Editor, Runner, RunnerSelection, Settings},
    names, process,
    storage::Store,
};
use anyhow::{Context, Result};
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Clear, List, ListItem, ListState, Paragraph, Row, Table},
};
use std::{
    io::{self, Stdout},
    time::Duration,
};

type Tui = Terminal<CrosstermBackend<Stdout>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Browse,
    Search,
    Create,
    Rename,
    DuplicatePlayground,
    ConfirmDelete,
    RunnerName,
    RunnerCommand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Playgrounds,
    SelectRunner,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    Menu,
    Help,
}

/// Shared editable text state for every single-line TUI input.
#[derive(Default)]
struct TextInput {
    value: String,
    cursor: usize,
}

impl TextInput {
    fn set(&mut self, value: String) {
        self.cursor = value.len();
        self.value = value;
    }

    fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
    }

    fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    fn handle_edit_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Left => {
                if let Some(previous) = previous_char_boundary(&self.value, self.cursor) {
                    self.cursor = previous;
                }
            }
            KeyCode::Right => {
                if let Some(next) = next_char_boundary(&self.value, self.cursor) {
                    self.cursor = next;
                }
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.value.len(),
            KeyCode::Backspace => {
                if let Some(previous) = previous_char_boundary(&self.value, self.cursor) {
                    self.value.replace_range(previous..self.cursor, "");
                    self.cursor = previous;
                }
            }
            KeyCode::Delete => {
                if let Some(next) = next_char_boundary(&self.value, self.cursor) {
                    self.value.replace_range(self.cursor..next, "");
                }
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.value.insert(self.cursor, ch);
                self.cursor += ch.len_utf8();
            }
            _ => return false,
        }
        true
    }
}

struct App {
    store: Store,
    settings: Settings,
    editor: Editor,
    names: Vec<String>,
    selected: usize,
    query: TextInput,
    mode: Mode,
    screens: Vec<Screen>,
    overlay: Option<Overlay>,
    menu_selection: usize,
    playground_selection: usize,
    runner_names: Vec<String>,
    runner_input_name: TextInput,
    runner_input_command: TextInput,
    editing_runner: Option<String>,
    input: TextInput,
    status: String,
    verbose: bool,
}

impl App {
    fn new(store: Store, settings: Settings, editor: Editor, verbose: bool) -> Result<Self> {
        let names = store.list()?;
        Ok(Self {
            store,
            settings,
            editor,
            names,
            selected: 0,
            query: TextInput::default(),
            mode: Mode::Browse,
            screens: vec![Screen::Playgrounds],
            overlay: None,
            menu_selection: 0,
            playground_selection: 0,
            runner_names: Vec::new(),
            runner_input_name: TextInput::default(),
            runner_input_command: TextInput::default(),
            editing_runner: None,
            input: TextInput::default(),
            status: String::new(),
            verbose,
        })
    }

    fn filtered(&self) -> Vec<&String> {
        self.names
            .iter()
            .filter(|name| {
                name.to_lowercase()
                    .contains(&self.query.value.to_lowercase())
            })
            .collect()
    }

    fn selected_name(&self) -> Option<String> {
        self.filtered()
            .get(self.selected)
            .map(|name| (*name).clone())
    }

    fn refresh(&mut self) -> Result<()> {
        self.names = self.store.list()?;
        self.selected = self.selected.min(self.filtered().len().saturating_sub(1));
        Ok(())
    }

    fn handle(&mut self, key: KeyEvent, terminal: &mut Tui) -> Result<bool> {
        if self.overlay.is_some() {
            return self.handle_overlay(key);
        }
        if matches!(key.code, KeyCode::Char('?'))
            && !matches!(
                self.mode,
                Mode::Search
                    | Mode::Create
                    | Mode::Rename
                    | Mode::DuplicatePlayground
                    | Mode::RunnerName
                    | Mode::RunnerCommand
            )
        {
            self.overlay = Some(Overlay::Help);
            return Ok(false);
        }
        if matches!(key.code, KeyCode::Char('m'))
            && matches!(self.mode, Mode::Browse)
            && !matches!(self.overlay, Some(Overlay::Help))
        {
            self.overlay = Some(Overlay::Menu);
            return Ok(false);
        }
        match self.screen() {
            Screen::SelectRunner => return self.handle_select_runner(key),
            Screen::Playgrounds => {}
        }
        match self.mode {
            Mode::Create | Mode::Rename | Mode::DuplicatePlayground => self.handle_input(key)?,
            Mode::RunnerName | Mode::RunnerCommand => self.handle_runner_input(key)?,
            Mode::ConfirmDelete => self.handle_delete_confirm(key)?,
            Mode::Search => self.handle_search(key),
            Mode::Browse => {
                let quit = self.handle_browse(key, terminal)?;
                self.playground_selection = self.selected;
                return Ok(quit);
            }
        }
        Ok(false)
    }

    fn screen(&self) -> Screen {
        *self.screens.last().unwrap_or(&Screen::Playgrounds)
    }

    fn handle_overlay(&mut self, key: KeyEvent) -> Result<bool> {
        match self.overlay {
            Some(Overlay::Help) => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Char('?')) {
                    self.overlay = None;
                }
            }
            Some(Overlay::Menu) => match key.code {
                KeyCode::Esc | KeyCode::Char('m') => self.overlay = None,
                KeyCode::Up => self.menu_selection = self.menu_selection.saturating_sub(1),
                KeyCode::Down => self.menu_selection = (self.menu_selection + 1).min(2),
                KeyCode::Enter => {
                    let choice = self.menu_selection.min(2);
                    self.overlay = None;
                    match choice {
                        0 => {
                            self.screens.truncate(1);
                            self.mode = Mode::Browse;
                            self.selected = self.playground_selection;
                        }
                        1 => {
                            self.playground_selection = self.selected;
                            self.screens = vec![Screen::Playgrounds, Screen::SelectRunner];
                            self.refresh_runner_names();
                            self.selected = self.runner_selection_index();
                        }
                        _ => return Ok(true),
                    }
                }
                KeyCode::Char('q') => return Ok(true),
                _ => {}
            },
            None => {}
        }
        Ok(false)
    }

    fn refresh_runner_names(&mut self) {
        self.runner_names = self.settings.runners.keys().cloned().collect();
        self.runner_names.sort_by_key(|name| name.to_lowercase());
    }

    fn runner_selection_index(&self) -> usize {
        match &self.settings.runner {
            RunnerSelection::Auto => 0,
            RunnerSelection::Disabled => 1,
            RunnerSelection::Named(name) => self
                .runner_names
                .iter()
                .position(|item| item == name)
                .map(|i| i + 2)
                .unwrap_or(0),
        }
    }

    fn handle_select_runner(&mut self, key: KeyEvent) -> Result<bool> {
        if matches!(self.mode, Mode::RunnerName | Mode::RunnerCommand) {
            self.handle_runner_input(key)?;
            return Ok(false);
        }
        match key.code {
            KeyCode::Esc => {
                self.screens.pop();
                self.selected = self.playground_selection;
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(self.runner_names.len() + 1),
            KeyCode::Char('n') => {
                self.editing_runner = None;
                self.runner_input_name.clear();
                self.runner_input_command.clear();
                self.mode = Mode::RunnerName;
            }
            KeyCode::Char('e') => match self.selected {
                0 => self.status = "automatic runner selection cannot be edited.".into(),
                1 => self.status = "disabled runner selection cannot be edited.".into(),
                i if self
                    .runner_names
                    .get(i - 2)
                    .is_some_and(|name| config::builtin_runners().contains_key(name)) =>
                {
                    self.begin_builtin_edit(i - 2);
                }
                i => self.begin_runner_edit(i - 2),
            },
            KeyCode::Char('D') if self.selected >= 2 => {
                if let Some(name) = self.runner_names.get(self.selected - 2).cloned() {
                    self.begin_runner_duplicate(&name);
                }
            }
            KeyCode::Char('d') | KeyCode::Delete
                if self.selected >= 2
                    && self
                        .runner_names
                        .get(self.selected - 2)
                        .is_some_and(|name| !config::builtin_runners().contains_key(name)) =>
            {
                if let Some(name) = self.runner_names.get(self.selected - 2).cloned() {
                    if self.settings.runner == RunnerSelection::Named(name.clone()) {
                        self.status = format!(
                            "'{name}' is currently selected; select another runner before removing it."
                        );
                    } else {
                        let mut custom = self.settings.custom_runners.clone();
                        custom.remove(&name);
                        match config::save_custom_runners(&self.store.config_path, &custom) {
                            Ok(()) => {
                                self.settings.custom_runners = custom;
                                self.settings.runners.remove(&name);
                                self.refresh_runner_names();
                                self.selected = self.selected.min(self.runner_names.len() + 1);
                                self.status = format!("removed runner '{name}'.");
                            }
                            Err(error) => {
                                self.status = format!("could not save runners: {error:#}")
                            }
                        }
                    }
                }
            }
            KeyCode::Enter => {
                let selection = match self.selected {
                    0 => RunnerSelection::Auto,
                    1 => RunnerSelection::Disabled,
                    i => RunnerSelection::Named(self.runner_names[i - 2].clone()),
                };
                match config::save_runner_selection(&self.store.config_path, &selection) {
                    Ok(()) => {
                        self.settings.runner = selection;
                        self.status = "runner selection saved.".into();
                        self.screens.pop();
                        self.selected = self.playground_selection;
                    }
                    Err(error) => {
                        self.status = format!("could not save runner selection: {error:#}")
                    }
                }
            }
            _ => {}
        }
        Ok(false)
    }

    fn begin_runner_edit(&mut self, index: usize) {
        if let Some(name) = self.runner_names.get(index).cloned() {
            if config::builtin_runners().contains_key(&name) {
                self.begin_builtin_edit(index);
                return;
            }
            self.editing_runner = Some(name.clone());
            self.runner_input_name.set(name.clone());
            self.runner_input_command.set(
                self.settings.runners[&name]
                    .command
                    .iter()
                    .map(|part| shell_words::quote(part).into_owned())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            self.mode = Mode::RunnerName;
        }
    }

    fn begin_builtin_edit(&mut self, index: usize) {
        if let Some(name) = self.runner_names.get(index).cloned() {
            self.editing_runner = Some(name.clone());
            self.runner_input_name.set(name.clone());
            self.runner_input_command.set(
                self.settings.runners[&name]
                    .command
                    .iter()
                    .map(|part| shell_words::quote(part).into_owned())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            self.mode = Mode::RunnerCommand;
        }
    }

    fn begin_runner_duplicate(&mut self, name: &str) {
        if let Some(runner) = self.settings.runners.get(name) {
            let existing = self.runner_names.iter().cloned().collect();
            self.editing_runner = None;
            self.runner_input_name.set(duplicate_name(name, &existing));
            self.runner_input_command.set(
                runner
                    .command
                    .iter()
                    .map(|part| shell_words::quote(part).into_owned())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            self.mode = Mode::RunnerName;
        }
    }

    fn handle_runner_input(&mut self, key: KeyEvent) -> Result<()> {
        let current = if self.mode == Mode::RunnerName {
            &mut self.runner_input_name
        } else {
            &mut self.runner_input_command
        };
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Browse;
                self.runner_input_name.clear();
                self.runner_input_command.clear();
                self.editing_runner = None;
            }
            _ if current.handle_edit_key(key) => {}
            KeyCode::Enter if self.mode == Mode::RunnerName => {
                if self.runner_input_name.value.trim().is_empty() {
                    self.status = "runner name cannot be empty.".into();
                } else {
                    self.mode = Mode::RunnerCommand;
                }
            }
            KeyCode::Enter => {
                let name = self.runner_input_name.value.trim().to_owned();
                if self.editing_runner.as_ref().is_some_and(|previous| {
                    config::builtin_runners().contains_key(previous) && previous != &name
                }) {
                    self.status =
                        "built-in runner names cannot be changed; edit the command instead.".into();
                    return Ok(());
                }
                if name == "auto" {
                    self.status = "'auto' is reserved for automatic runner selection.".into();
                    return Ok(());
                }
                if self.editing_runner.as_ref().is_some_and(|previous| {
                    previous != &name
                        && self.settings.runner == RunnerSelection::Named(previous.clone())
                }) {
                    self.status = "select another runner before renaming the active runner.".into();
                    return Ok(());
                }
                match shell_words::split(self.runner_input_command.value.trim()) {
                    Ok(command) if !command.is_empty() => {
                        if self.editing_runner.as_deref() != Some(&name)
                            && self.settings.runners.contains_key(&name)
                        {
                            self.status =
                                format!("runner '{name}' already exists; edit it instead.");
                            return Ok(());
                        }
                        let mut custom = self.settings.custom_runners.clone();
                        if let Some(previous) = &self.editing_runner
                            && previous != &name
                            && !config::builtin_runners().contains_key(previous)
                        {
                            custom.remove(previous);
                        }
                        custom.insert(name.clone(), Runner { command });
                        match config::save_custom_runners(&self.store.config_path, &custom) {
                            Ok(()) => {
                                self.settings.custom_runners = custom.clone();
                                self.settings.runners = config::builtin_runners();
                                self.settings.runners.extend(custom);
                                self.refresh_runner_names();
                                let index = self
                                    .runner_names
                                    .iter()
                                    .position(|n| n == &name)
                                    .unwrap_or(0);
                                self.selected = if self.screen() == Screen::SelectRunner {
                                    index + 2
                                } else {
                                    index
                                };
                                self.status = format!("saved runner '{name}'.");
                                self.mode = Mode::Browse;
                                self.editing_runner = None;
                            }
                            Err(error) => {
                                self.status = format!("could not save runners: {error:#}")
                            }
                        }
                    }
                    _ => {
                        self.status =
                            "runner command must contain a program and valid arguments.".into()
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_input(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Browse;
                self.input.clear();
            }
            KeyCode::Enter => {
                let name = self.input.value.trim().to_owned();
                match self.mode {
                    Mode::Create => {
                        let name = if name.is_empty() {
                            names::generate(&self.store.name_set()?)
                        } else {
                            name
                        };
                        match self.store.create(&name, self.settings.git_init) {
                            Ok(_) => {
                                self.status = format!("created '{name}'.");
                                self.refresh()?;
                                self.selected = self
                                    .filtered()
                                    .iter()
                                    .position(|playground| playground.as_str() == name)
                                    .unwrap_or(self.selected);
                            }
                            Err(error) => self.status = error.to_string().to_lowercase(),
                        }
                    }
                    Mode::Rename => {
                        if let Some(old) = self.selected_name() {
                            match self.store.rename(&old, &name) {
                                Ok(()) => {
                                    self.status = format!("renamed '{old}' to '{name}'.");
                                    self.refresh()?;
                                }
                                Err(error) => self.status = error.to_string().to_lowercase(),
                            }
                        }
                    }
                    Mode::DuplicatePlayground => {
                        if let Some(source) = self.selected_name() {
                            match self.store.duplicate(&source, &name, self.settings.git_init) {
                                Ok(_) => {
                                    self.status = format!("duplicated '{source}' as '{name}'.");
                                    self.refresh()?;
                                    self.selected = self
                                        .filtered()
                                        .iter()
                                        .position(|playground| playground.as_str() == name)
                                        .unwrap_or(self.selected);
                                }
                                Err(error) => self.status = error.to_string().to_lowercase(),
                            }
                        }
                    }
                    _ => {}
                }
                self.input.clear();
                self.mode = Mode::Browse;
            }
            _ => {
                self.input.handle_edit_key(key);
            }
        }
        Ok(())
    }

    fn handle_delete_confirm(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                if let Some(name) = self.selected_name() {
                    match self.store.delete(&name) {
                        Ok(()) => {
                            self.status = format!("deleted '{name}'.");
                            self.query.clear();
                            self.refresh()?;
                        }
                        Err(error) => self.status = error.to_string().to_lowercase(),
                    }
                    self.mode = Mode::Browse;
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.mode = Mode::Browse;
                self.status = "deletion cancelled.".into();
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_search(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.query.clear();
                self.selected = 0;
                self.mode = Mode::Browse;
            }
            KeyCode::Enter => self.mode = Mode::Browse,
            KeyCode::Backspace => {
                self.query.handle_edit_key(key);
                self.selected = 0;
            }
            KeyCode::Char(_) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.query.handle_edit_key(key);
                self.selected = 0;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End | KeyCode::Delete => {
                self.query.handle_edit_key(key);
                self.selected = 0;
            }
            _ => {}
        }
    }

    fn handle_browse(&mut self, key: KeyEvent, terminal: &mut Tui) -> Result<bool> {
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => return Ok(true),
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => {
                self.selected = (self.selected + 1).min(self.filtered().len().saturating_sub(1))
            }
            KeyCode::Enter => {
                if let Some(name) = self.selected_name() {
                    self.open(&name, terminal)?;
                }
            }
            KeyCode::Esc if !self.query.is_empty() => {
                self.query.clear();
                self.selected = 0;
            }
            KeyCode::Char('/') => {
                self.query.clear();
                self.mode = Mode::Search;
            }
            KeyCode::Char('n') if self.query.is_empty() => {
                self.mode = Mode::Create;
                self.input.clear();
            }
            KeyCode::Char('r') if self.query.is_empty() && self.selected_name().is_some() => {
                self.mode = Mode::Rename;
                self.input.set(self.selected_name().unwrap_or_default());
            }
            KeyCode::Char('D') if self.query.is_empty() && self.selected_name().is_some() => {
                let source = self.selected_name().unwrap_or_default();
                let existing = self.store.name_set()?;
                self.mode = Mode::DuplicatePlayground;
                self.input.set(duplicate_name(&source, &existing));
            }
            KeyCode::Char('d') if self.query.is_empty() && self.selected_name().is_some() => {
                self.mode = Mode::ConfirmDelete
            }
            _ => {}
        }
        Ok(false)
    }

    fn open(&mut self, name: &str, terminal: &mut Tui) -> Result<()> {
        let path = self.store.absolute(name)?;
        restore_terminal()?;
        let result = process::open_playground(&path, self.editor, &self.settings, self.verbose);
        if let Err(error) = setup_terminal(terminal) {
            let _ = restore_terminal();
            return Err(error);
        }
        match result {
            Ok(messages) => {
                self.status = relative_status_paths(&messages.join(" "), &path).to_lowercase()
            }
            Err(error) => {
                self.status = relative_status_paths(&format!("{error:#}"), &path).to_lowercase()
            }
        }
        Ok(())
    }
}

fn relative_status_paths(message: &str, playground: &std::path::Path) -> String {
    let root = playground.to_string_lossy();
    let name = playground
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| "playground".into());
    let mut result = String::with_capacity(message.len());
    let mut remaining = message;
    while let Some(index) = remaining.find(root.as_ref()) {
        let end = index + root.len();
        let before = remaining[..index].chars().next_back();
        let after = remaining[end..].chars().next();
        let starts_path = before.is_none_or(|ch| !is_path_character(ch));
        let child_path = after == Some('/');
        let standalone_path = after.is_none_or(|ch| !is_path_character(ch));

        if starts_path && (child_path || standalone_path) {
            result.push_str(&remaining[..index]);
            if child_path {
                result.push_str(&name);
                result.push('/');
                remaining = &remaining[end + 1..];
            } else {
                result.push_str(&name);
                remaining = &remaining[end..];
            }
        } else {
            result.push_str(&remaining[..end]);
            remaining = &remaining[end..];
        }
    }
    result.push_str(remaining);
    result
}

fn is_path_character(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/')
}

pub fn run(store: Store, settings: Settings, editor: Editor, verbose: bool) -> Result<()> {
    let mut terminal = Tui::new(CrosstermBackend::new(io::stdout()))?;
    let setup = setup_terminal(&mut terminal);
    if let Err(error) = setup {
        let _ = restore_terminal();
        return Err(error);
    }
    let result = run_loop(&mut terminal, store, settings, editor, verbose);
    let cleanup = restore_terminal();
    result.and(cleanup)
}

fn run_loop(
    terminal: &mut Tui,
    store: Store,
    settings: Settings,
    editor: Editor,
    verbose: bool,
) -> Result<()> {
    let mut app = App::new(store, settings, editor, verbose)?;
    loop {
        terminal.draw(|frame| draw(frame, &app))?;
        if event::poll(Duration::from_millis(200))?
            && let Event::Key(key) = event::read()?
            && key.kind == event::KeyEventKind::Press
            && app.handle(key, terminal)?
        {
            break;
        }
    }
    Ok(())
}

fn draw(frame: &mut ratatui::Frame, app: &App) {
    match app.screen() {
        Screen::Playgrounds => draw_playgrounds(frame, app),
        Screen::SelectRunner => draw_runner_selection(frame, app),
    }
    if let Some(overlay) = app.overlay {
        draw_overlay(frame, app, overlay);
    }
}

fn draw_playgrounds(frame: &mut ratatui::Frame, app: &App) {
    let input = input_prompt(app);
    let has_status = !app.status.is_empty();
    let mut constraints = vec![Constraint::Length(1), Constraint::Length(1)];
    if input.is_some() {
        constraints.push(Constraint::Length(1));
    }
    constraints.extend([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(3),
    ]);
    if has_status {
        constraints.push(Constraint::Length(1));
    }
    constraints.push(Constraint::Length(1));
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(frame.area());

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::raw("cargo-garden "),
            Span::styled(
                concat!("v", env!("CARGO_PKG_VERSION")),
                Style::default().add_modifier(Modifier::DIM),
            ),
        ])),
        areas[0],
    );
    frame.render_widget(
        Paragraph::new("─".repeat(usize::from(frame.area().width)))
            .style(Style::default().add_modifier(Modifier::DIM)),
        areas[1],
    );

    let mut area_index = 2;
    if let Some((prompt, cursor_offset)) = input {
        frame.render_widget(Paragraph::new(prompt.as_str()), areas[area_index]);
        if let Some(cursor_offset) = cursor_offset
            && areas[area_index].width > 0
        {
            let x = areas[area_index]
                .x
                .saturating_add(cursor_offset.min(usize::from(areas[area_index].width - 1)) as u16);
            frame.set_cursor_position((x, areas[area_index].y));
        }
        area_index += 1;
    }

    let filtered = app.filtered();
    area_index += 1;
    let section_title = if filtered.is_empty() {
        "playgrounds".to_owned()
    } else {
        format!("playgrounds ({})", filtered.len())
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            section_title,
            Style::default().add_modifier(Modifier::DIM),
        ))),
        areas[area_index],
    );
    area_index += 1;
    area_index += 1;

    let items = filtered
        .iter()
        .map(|name| ListItem::new(format!("  {name}")))
        .collect::<Vec<_>>();
    let items = if items.is_empty() {
        vec![
            ListItem::new("  no playgrounds found")
                .style(Style::default().add_modifier(Modifier::DIM)),
        ]
    } else {
        items
    };
    let mut state = ListState::default();
    state.select((!filtered.is_empty()).then_some(app.selected));
    let list = List::new(items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("· ");
    frame.render_stateful_widget(list, areas[area_index], &mut state);
    area_index += 1;

    if has_status {
        frame.render_widget(
            Paragraph::new(app.status.as_str()).style(Style::default().add_modifier(Modifier::DIM)),
            areas[area_index],
        );
        area_index += 1;
    }
    frame.render_widget(shortcuts(), areas[area_index]);
}

fn draw_runner_selection(frame: &mut ratatui::Frame, app: &App) {
    draw_header(frame);
    let area = frame.area();
    let body = Rect {
        x: area.x,
        y: area.y.saturating_add(
            if matches!(app.mode, Mode::RunnerName | Mode::RunnerCommand) {
                4
            } else {
                3
            },
        ),
        width: area.width,
        height: area.height.saturating_sub(
            if matches!(app.mode, Mode::RunnerName | Mode::RunnerCommand) {
                5
            } else {
                4
            },
        ),
    };
    let mut entries = vec!["auto".to_owned(), "disabled".to_owned()];
    entries.extend(app.runner_names.iter().cloned());
    let current = app.runner_selection_index();
    let items = entries
        .iter()
        .enumerate()
        .map(|(i, text)| {
            ListItem::new(format!("  {text}{}", if i == current { "  *" } else { "" }))
        })
        .collect::<Vec<_>>();
    let mut state = ListState::default();
    state.select(Some(app.selected.min(items.len().saturating_sub(1))));
    let title_y = area.y.saturating_add(2);
    frame.render_widget(
        Paragraph::new("select runner").style(Style::default().add_modifier(Modifier::DIM)),
        Rect {
            y: title_y,
            height: 1,
            ..area
        },
    );
    if matches!(app.mode, Mode::RunnerName | Mode::RunnerCommand) {
        let (label, text) = if app.mode == Mode::RunnerName {
            ("runner name: ", &app.runner_input_name)
        } else {
            ("command: ", &app.runner_input_command)
        };
        let y = title_y.saturating_add(1);
        frame.render_widget(
            Paragraph::new(format!("{label}{}", text.value)),
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            },
        );
        let cursor_offset = label.len() + text.value[..text.cursor].chars().count();
        let cursor_x = area
            .x
            .saturating_add(cursor_offset.min(usize::from(area.width.saturating_sub(1))) as u16);
        frame.set_cursor_position((cursor_x, y));
    }
    frame.render_stateful_widget(
        List::new(items)
            .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
            .highlight_symbol("· "),
        body,
        &mut state,
    );
    if matches!(app.mode, Mode::RunnerName | Mode::RunnerCommand) {
        draw_status_footer(
            frame,
            app,
            &[("enter", " continue/save"), ("esc", " cancel")],
        );
    } else {
        draw_status_footer(
            frame,
            app,
            &[
                ("↑/↓", " move"),
                ("enter", " select"),
                ("n", " new"),
                ("?", " help"),
                ("esc", " back"),
            ],
        );
    }
}

fn draw_header(frame: &mut ratatui::Frame) {
    let area = frame.area();
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::raw("cargo-garden "),
            Span::styled(
                concat!("v", env!("CARGO_PKG_VERSION")),
                Style::default().add_modifier(Modifier::DIM),
            ),
        ])),
        Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: 1,
        },
    );
    frame.render_widget(
        Paragraph::new("─".repeat(usize::from(area.width)))
            .style(Style::default().add_modifier(Modifier::DIM)),
        Rect {
            x: area.x,
            y: area.y.saturating_add(1),
            width: area.width,
            height: 1,
        },
    );
}

fn draw_status_footer(
    frame: &mut ratatui::Frame,
    app: &App,
    entries: &[(&'static str, &'static str)],
) {
    let area = frame.area();
    let footer_y = area.y.saturating_add(area.height.saturating_sub(1));
    if !app.status.is_empty() && area.height > 1 {
        frame.render_widget(
            Paragraph::new(app.status.as_str()).style(Style::default().add_modifier(Modifier::DIM)),
            Rect {
                x: area.x,
                y: footer_y.saturating_sub(1),
                width: area.width,
                height: 1,
            },
        );
    }
    frame.render_widget(
        footer_line(entries),
        Rect {
            x: area.x,
            y: footer_y,
            width: area.width,
            height: 1,
        },
    );
}

fn draw_overlay(frame: &mut ratatui::Frame, app: &App, overlay: Overlay) {
    if overlay == Overlay::Help {
        draw_help_popup(frame, app);
        return;
    }
    let area = centered_rect(65, 7, frame.area());
    frame.render_widget(Clear, area);
    let items = ["playgrounds", "runners", "quit"]
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let style = if i == app.menu_selection {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default()
            };
            ListItem::new(format!("  {line}")).style(style)
        })
        .collect::<Vec<_>>();
    frame.render_widget(
        List::new(items).block(Block::default().title(" menu ").borders(Borders::ALL)),
        area,
    );
}

fn help_entries(screen: Screen) -> (&'static str, &'static [(&'static str, &'static str)]) {
    match screen {
        Screen::Playgrounds => (
            " playgrounds help ",
            &[
                ("↑ / ↓", "Move through playgrounds"),
                ("Enter", "Open selected playground"),
                ("/", "Search by name"),
                ("n", "Create a playground"),
                ("r", "Rename selected playground"),
                ("D", "Duplicate selected playground"),
                ("d", "Delete selected playground (confirm first)"),
                ("m", "Open the main menu"),
                ("q", "Quit cargo-garden"),
                ("Esc", "Clear active search"),
            ],
        ),
        Screen::SelectRunner => (
            " runners help ",
            &[
                ("↑ / ↓", "Move through runner options"),
                ("Enter", "Select runner and save"),
                ("n", "Create a runner"),
                ("e", "Edit selected runner"),
                ("D", "Duplicate selected runner (Shift+d)"),
                ("d / Del", "Delete selected custom runner"),
                ("?", "Show this help"),
                ("Esc", "Return to playgrounds"),
                ("Built-ins", "Edit command directly; cannot be deleted"),
            ],
        ),
    }
}

fn draw_help_popup(frame: &mut ratatui::Frame, app: &App) {
    let (title, entries) = help_entries(app.screen());
    let key_width = entries
        .iter()
        .map(|(key, _)| key.chars().count())
        .max()
        .unwrap_or(3)
        .max("Key".chars().count()) as u16;
    let action_width = entries
        .iter()
        .map(|(_, action)| action.chars().count())
        .max()
        .unwrap_or(0) as u16;
    let desired_width = key_width
        .saturating_add(action_width)
        .saturating_add(7)
        .max(42);
    let max_width = frame.area().width.saturating_mul(9) / 10;
    let width = desired_width.min(max_width).max(1);
    let height = (entries.len() as u16 + 4).min(frame.area().height);
    let area = centered_size_rect(width, height, frame.area());
    frame.render_widget(Clear, area);

    let key_column = key_width.saturating_add(2).min(width.saturating_sub(4));
    let rows = entries.iter().map(|(key, action)| {
        Row::new(vec![
            Cell::from(*key).style(Style::default().add_modifier(Modifier::BOLD)),
            Cell::from(*action),
        ])
    });
    let table = Table::new(rows, [Constraint::Length(key_column), Constraint::Min(1)])
        .header(
            Row::new(vec!["KEY", "ACTION"])
                .style(Style::default().add_modifier(Modifier::DIM | Modifier::BOLD)),
        )
        .column_spacing(1)
        .block(Block::default().title(title).borders(Borders::ALL));
    frame.render_widget(table, area);
}

fn centered_rect(width_percent: u16, height: u16, area: Rect) -> Rect {
    let width = area
        .width
        .saturating_mul(width_percent)
        .saturating_div(100)
        .max(1)
        .min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn centered_size_rect(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn previous_char_boundary(text: &str, cursor: usize) -> Option<usize> {
    text.char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index < cursor)
        .last()
}

fn next_char_boundary(text: &str, cursor: usize) -> Option<usize> {
    text.char_indices()
        .map(|(index, _)| index)
        .find(|index| *index > cursor)
        .or_else(|| (cursor < text.len()).then_some(text.len()))
}

fn duplicate_name(source: &str, existing: &std::collections::HashSet<String>) -> String {
    for number in 1u32.. {
        let suffix = if number == 1 {
            "-copy".to_owned()
        } else {
            format!("-copy-{number}")
        };
        let available = 64usize.saturating_sub(suffix.len());
        let mut end = source.len().min(available);
        while !source.is_char_boundary(end) {
            end -= 1;
        }
        let candidate = format!("{}{suffix}", &source[..end]);
        if !existing
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
    }
    unreachable!("suffix sequence always produces an available name")
}

fn input_prompt(app: &App) -> Option<(String, Option<usize>)> {
    match app.mode {
        Mode::Create => {
            let label = "name (optional): ";
            Some((
                format!("{label}{}", app.input.value),
                Some(label.len() + app.input.value[..app.input.cursor].chars().count()),
            ))
        }
        Mode::Rename => {
            let label = "name: ";
            Some((
                format!("{label}{}", app.input.value),
                Some(label.len() + app.input.value[..app.input.cursor].chars().count()),
            ))
        }
        Mode::DuplicatePlayground => {
            let label = "duplicate as: ";
            Some((
                format!("{label}{}", app.input.value),
                Some(label.len() + app.input.value[..app.input.cursor].chars().count()),
            ))
        }
        Mode::Search => {
            let label = "search: ";
            Some((
                format!("{label}{}", app.query.value),
                Some(label.len() + app.query.value[..app.query.cursor].chars().count()),
            ))
        }
        Mode::ConfirmDelete => Some((
            format!(
                "delete '{}' permanently? (y/n)",
                app.selected_name().unwrap_or_default()
            ),
            None,
        )),
        Mode::RunnerName => Some((
            format!("runner name: {}", app.runner_input_name.value),
            Some(
                13 + app.runner_input_name.value[..app.runner_input_name.cursor]
                    .chars()
                    .count(),
            ),
        )),
        Mode::RunnerCommand => Some((
            format!("command: {}", app.runner_input_command.value),
            Some(
                9 + app.runner_input_command.value[..app.runner_input_command.cursor]
                    .chars()
                    .count(),
            ),
        )),
        Mode::Browse if !app.query.is_empty() => {
            let label = "search: ";
            Some((
                format!("{label}{}", app.query.value),
                Some(label.len() + app.query.value[..app.query.cursor].chars().count()),
            ))
        }
        Mode::Browse => None,
    }
}

fn footer_line(entries: &[(&'static str, &'static str)]) -> Line<'static> {
    let key_style = Style::default().add_modifier(Modifier::BOLD);
    let description_style = Style::default().add_modifier(Modifier::DIM);
    let mut spans = Vec::with_capacity(entries.len() * 2 + entries.len() - 1);
    for (index, (key, description)) in entries.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled("  ·  ", description_style));
        }
        spans.push(Span::styled(*key, key_style));
        spans.push(Span::styled(*description, description_style));
    }
    Line::from(spans)
}

fn shortcuts() -> Line<'static> {
    footer_line(&[
        ("↑/↓", " move"),
        ("/", " search"),
        ("n", " new"),
        ("?", " help"),
        ("m", " menu"),
        ("q", " quit"),
    ])
}

fn setup_terminal(terminal: &mut Tui) -> Result<()> {
    enable_raw_mode().context("Could not enable raw terminal mode")?;
    execute!(terminal.backend_mut(), EnterAlternateScreen)
        .context("Could not enter alternate screen")?;
    terminal.clear()?;
    Ok(())
}

fn restore_terminal() -> Result<()> {
    disable_raw_mode().context("Could not restore terminal mode")?;
    execute!(io::stdout(), LeaveAlternateScreen).context("Could not leave alternate screen")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{RunnerSelection, builtin_runners};
    use ratatui::backend::{Backend, TestBackend};

    fn cursor_for(mode: Mode, input: &str) -> ratatui::layout::Position {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::initialize(temp.path().join("garden")).unwrap();
        let mut app = App::new(
            store,
            Settings {
                runner: RunnerSelection::Disabled,
                runners: builtin_runners(),
                custom_runners: std::collections::HashMap::new(),
                git_init: false,
            },
            Editor::Zed,
            false,
        )
        .unwrap();
        app.mode = mode;
        match mode {
            Mode::Search => app.query.set(input.into()),
            Mode::Create | Mode::Rename | Mode::DuplicatePlayground => app.input.set(input.into()),
            Mode::Browse | Mode::ConfirmDelete | Mode::RunnerName | Mode::RunnerCommand => {
                unreachable!()
            }
        }

        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        terminal.backend_mut().get_cursor_position().unwrap()
    }

    #[test]
    fn cursor_is_placed_at_the_end_of_each_active_input() {
        assert_eq!(cursor_for(Mode::Search, "abc"), (11, 2).into());
        assert_eq!(cursor_for(Mode::Create, "abc"), (20, 2).into());
        assert_eq!(cursor_for(Mode::Rename, "abc"), (9, 2).into());
    }

    #[test]
    fn creating_playground_selects_it_without_opening_it() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::initialize(temp.path().join("garden")).unwrap();
        let mut app = App::new(
            store,
            Settings {
                runner: RunnerSelection::Disabled,
                runners: builtin_runners(),
                custom_runners: std::collections::HashMap::new(),
                git_init: false,
            },
            Editor::Zed,
            false,
        )
        .unwrap();
        app.mode = Mode::Create;
        app.input.set("new-playground".into());

        app.handle_input(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .unwrap();

        assert_eq!(app.names, ["new-playground"]);
        assert_eq!(app.selected_name().as_deref(), Some("new-playground"));
        assert_eq!(app.status, "created 'new-playground'.");
        assert!(matches!(app.mode, Mode::Browse));
    }

    #[test]
    fn runner_input_supports_cursor_movement_and_middle_edits() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::initialize(temp.path().join("garden")).unwrap();
        let mut app = App::new(
            store,
            Settings {
                runner: RunnerSelection::Disabled,
                runners: builtin_runners(),
                custom_runners: std::collections::HashMap::new(),
                git_init: false,
            },
            Editor::Zed,
            false,
        )
        .unwrap();
        app.screens.push(Screen::SelectRunner);
        app.mode = Mode::RunnerCommand;
        app.runner_input_command.set("ab".into());
        app.runner_input_command.cursor = 1;

        app.handle_runner_input(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE))
            .unwrap();
        app.handle_runner_input(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .unwrap();
        assert_eq!(app.runner_input_command.value, "xab");
        assert_eq!(app.runner_input_command.cursor, 1);

        app.handle_runner_input(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE))
            .unwrap();
        app.handle_runner_input(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE))
            .unwrap();
        assert_eq!(app.runner_input_command.value, "xa");
        app.handle_runner_input(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE))
            .unwrap();
        assert_eq!(app.runner_input_command.value, "x");
    }

    #[test]
    fn playground_search_uses_the_shared_editable_text_input() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::initialize(temp.path().join("garden")).unwrap();
        let mut app = App::new(
            store,
            Settings {
                runner: RunnerSelection::Disabled,
                runners: builtin_runners(),
                custom_runners: std::collections::HashMap::new(),
                git_init: false,
            },
            Editor::Zed,
            false,
        )
        .unwrap();
        app.mode = Mode::Search;
        app.query.set("ab".into());
        app.query.cursor = 1;

        app.handle_search(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        app.handle_search(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));

        assert_eq!(app.query.value, "xab");
        assert_eq!(app.query.cursor, 1);
    }

    #[test]
    fn editing_builtin_runner_opens_command_without_name_input() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::initialize(temp.path().join("garden")).unwrap();
        let mut app = App::new(
            store,
            Settings {
                runner: RunnerSelection::Auto,
                runners: builtin_runners(),
                custom_runners: std::collections::HashMap::new(),
                git_init: false,
            },
            Editor::Zed,
            false,
        )
        .unwrap();
        app.refresh_runner_names();
        let bacon_index = app
            .runner_names
            .iter()
            .position(|name| name == "bacon")
            .unwrap();
        app.begin_builtin_edit(bacon_index);

        assert!(app.mode == Mode::RunnerCommand);
        assert_eq!(app.runner_input_name.value, "bacon");
        assert_eq!(app.runner_input_command.value, "bacon run");
    }

    #[test]
    fn shared_footer_emphasizes_keys_and_dims_descriptions() {
        let line = footer_line(&[("n", " new")]);
        assert_eq!(line.spans[0].content, "n");
        assert!(line.spans[0].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(line.spans[1].content, " new");
        assert!(line.spans[1].style.add_modifier.contains(Modifier::DIM));
    }

    #[test]
    fn help_entries_have_consistent_key_action_columns() {
        for screen in [Screen::Playgrounds, Screen::SelectRunner] {
            let (_, rows) = help_entries(screen);
            assert!(!rows.is_empty());
            assert!(
                rows.iter()
                    .all(|(key, action)| !key.is_empty() && !action.is_empty())
            );
        }
    }

    #[test]
    fn duplicate_name_is_unique_and_respects_the_name_limit() {
        let existing =
            std::collections::HashSet::from(["sample-copy".to_owned(), "sample-copy-2".to_owned()]);
        assert_eq!(duplicate_name("sample", &existing), "sample-copy-3");

        let long = "a".repeat(64);
        let candidate = duplicate_name(&long, &std::collections::HashSet::new());
        assert!(candidate.len() <= 64);
        assert!(candidate.ends_with("-copy"));
    }

    #[test]
    fn status_paths_are_relative_to_the_playground() {
        let playground = std::path::Path::new("/garden/playground");
        assert_eq!(
            relative_status_paths(
                "opened /garden/playground/src/main.rs in the current zed session; root /garden/playground",
                playground,
            ),
            "opened playground/src/main.rs in the current zed session; root playground"
        );
        assert_eq!(
            relative_status_paths("other /garden/playground-old/file", playground),
            "other /garden/playground-old/file"
        );
    }
}
