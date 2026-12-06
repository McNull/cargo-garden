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
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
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
            status: "Welcome to cargo-garden. Press ? for shortcuts.".into(),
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
                                self.status = format!("Created '{name}'. Opening…");
                                self.refresh()?;
                                self.open(&name, terminal)?;
                            }
                            Err(error) => self.status = error.to_string(),
                        }
                    }
                    Mode::Rename => {
                        if let Some(old) = self.selected_name() {
                            match self.store.rename(&old, &name) {
                                Ok(()) => {
                                    self.status = format!("Renamed '{old}' to '{name}'.");
                                    self.refresh()?;
                                }
                                Err(error) => self.status = error.to_string(),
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
                            self.status = format!("Deleted '{name}'.");
                            self.query.clear();
                            self.refresh()?;
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                    self.mode = Mode::Browse;
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.mode = Mode::Browse;
                self.status = "Deletion cancelled.".into();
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
            KeyCode::Char('?') => {
                self.status =
                    "↑/↓ navigate  Enter open  / search  n new  r rename  d delete  q quit".into()
            }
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
                self.status = "Type to search; press Esc to clear search.".into();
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
            Ok(messages) => self.status = messages.join(" "),
            Err(error) => self.status = format!("{error:#}"),
        }
        Ok(())
    }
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
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(3),
            Constraint::Length(2),
        ])
        .split(frame.area());
    let title = Paragraph::new(Line::from(vec![
        Span::styled(
            " cargo-garden ",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("Local Rust playgrounds"),
    ]))
    .block(Block::default().borders(Borders::ALL));
    frame.render_widget(title, areas[0]);
    let filtered = app.filtered();
    let items = filtered
        .iter()
        .map(|name| ListItem::new(format!("  {name}")))
        .collect::<Vec<_>>();
    let mut state = ListState::default();
    state.select((!filtered.is_empty()).then_some(app.selected));
    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" Playgrounds ({}) ", filtered.len()))
                .borders(Borders::ALL),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(list, areas[1], &mut state);
    let prompt = match app.mode {
        Mode::Create => format!("New playground name (blank = generated): {}", app.input),
        Mode::Rename => format!("Rename playground: {}", app.input),
        Mode::Search => format!("Search: {}", app.query),
        Mode::ConfirmDelete => format!(
            "Delete '{}' permanently? (y/n)",
            app.selected_name().unwrap_or_default()
        ),
        Mode::Browse if !app.query.is_empty() => format!("Search: {}", app.query),
        Mode::Browse => app.status.clone(),
    };
    frame.render_widget(
        Paragraph::new(prompt).wrap(Wrap { trim: true }).block(
            Block::default()
                .title(" Status / input ")
                .borders(Borders::ALL),
        ),
        areas[2],
    );
    let active_input = match app.mode {
        Mode::Search => Some(format!("Search: {}", app.query)),
        Mode::Create => Some(format!(
            "New playground name (blank = generated): {}",
            app.input
        )),
        Mode::Rename => Some(format!("Rename playground: {}", app.input)),
        Mode::Browse | Mode::ConfirmDelete => None,
    };
    if let Some(prompt) = active_input {
        let inner = areas[2].inner(ratatui::layout::Margin::new(1, 1));
        if inner.width > 0 && inner.height > 0 {
            let prompt_width = ratatui::text::Text::from(prompt.as_str()).width();
            let x = inner
                .x
                .saturating_add(prompt_width.min(usize::from(inner.width - 1)) as u16);
            frame.set_cursor_position((x, inner.y));
        }
    }
    frame.render_widget(
        Paragraph::new("↑/↓ move · Enter open · / search · n new · r rename · d delete · q quit"),
        areas[3],
    );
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
        assert_eq!(cursor_for(Mode::Search, "abc"), (12, 20).into());
        assert_eq!(cursor_for(Mode::Create, "abc"), (45, 20).into());
        assert_eq!(cursor_for(Mode::Rename, "abc"), (23, 20).into());
    }
}
