use crate::{
    config::{Editor, Settings},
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
    layout::{Constraint, Direction, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};
use std::{
    io::{self, Stdout},
    time::Duration,
};

type Tui = Terminal<CrosstermBackend<Stdout>>;

#[derive(Clone, Copy)]
enum Mode {
    Browse,
    Search,
    Create,
    Rename,
    ConfirmDelete,
}

struct App {
    store: Store,
    settings: Settings,
    editor: Editor,
    names: Vec<String>,
    selected: usize,
    query: String,
    mode: Mode,
    input: String,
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
            query: String::new(),
            mode: Mode::Browse,
            input: String::new(),
            status: String::new(),
            verbose,
        })
    }

    fn filtered(&self) -> Vec<&String> {
        self.names
            .iter()
            .filter(|name| name.to_lowercase().contains(&self.query.to_lowercase()))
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
        match self.mode {
            Mode::Create | Mode::Rename => self.handle_input(key, terminal)?,
            Mode::ConfirmDelete => self.handle_delete_confirm(key)?,
            Mode::Search => self.handle_search(key),
            Mode::Browse => return self.handle_browse(key, terminal),
        }
        Ok(false)
    }

    fn handle_input(&mut self, key: KeyEvent, terminal: &mut Tui) -> Result<()> {
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Browse;
                self.input.clear();
            }
            KeyCode::Enter => {
                let name = self.input.trim().to_owned();
                match self.mode {
                    Mode::Create => {
                        let name = if name.is_empty() {
                            names::generate(&self.store.name_set()?)
                        } else {
                            name
                        };
                        match self.store.create(&name, self.settings.git_init) {
                            Ok(_) => {
                                self.status = format!("created '{name}'. opening…");
                                self.refresh()?;
                                self.open(&name, terminal)?;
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
                    _ => {}
                }
                self.input.clear();
                self.mode = Mode::Browse;
            }
            KeyCode::Backspace => {
                self.input.pop();
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.input.push(ch)
            }
            _ => {}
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
                self.query.pop();
                self.selected = 0;
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.query.push(ch);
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
                self.input = self.selected_name().unwrap_or_default();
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

fn input_prompt(app: &App) -> Option<(String, Option<usize>)> {
    match app.mode {
        Mode::Create => {
            let label = "name (optional): ";
            Some((
                format!("{label}{}", app.input),
                Some(label.len() + app.input.len()),
            ))
        }
        Mode::Rename => {
            let label = "name: ";
            Some((
                format!("{label}{}", app.input),
                Some(label.len() + app.input.len()),
            ))
        }
        Mode::Search => {
            let label = "search: ";
            Some((
                format!("{label}{}", app.query),
                Some(label.len() + app.query.len()),
            ))
        }
        Mode::ConfirmDelete => Some((
            format!(
                "delete '{}' permanently? (y/n)",
                app.selected_name().unwrap_or_default()
            ),
            None,
        )),
        Mode::Browse if !app.query.is_empty() => {
            let label = "search: ";
            Some((
                format!("{label}{}", app.query),
                Some(label.len() + app.query.len()),
            ))
        }
        Mode::Browse => None,
    }
}

fn shortcuts() -> Line<'static> {
    let key_style = Style::default().add_modifier(Modifier::BOLD);
    let description_style = Style::default().add_modifier(Modifier::DIM);
    let entries = [
        ("↑/↓", " move"),
        ("enter", " open"),
        ("/", " search"),
        ("n", " new"),
        ("r", " rename"),
        ("d", " delete"),
        ("q", " quit"),
    ];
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
                git_init: false,
            },
            Editor::Zed,
            false,
        )
        .unwrap();
        app.mode = mode;
        match mode {
            Mode::Search => app.query = input.into(),
            Mode::Create | Mode::Rename => app.input = input.into(),
            Mode::Browse | Mode::ConfirmDelete => unreachable!(),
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
