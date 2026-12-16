//! The styles of the terminal: the terminal's own 16 colours and attributes only, so the app
//! looks right on a light or dark theme and over SSH; no colour at all where `NO_COLOR` is set
//! (https://no-color.org), the attributes (bold, reverse, underline) staying.
use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub color: bool,
}

impl Theme {
    /// Colour unless `NO_COLOR` is set to anything but the empty text.
    pub fn from_env() -> Self {
        Theme {
            color: std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()),
        }
    }

    /// `s`, without its colours where there are none.
    fn s(&self, s: Style) -> Style {
        if self.color {
            s
        } else {
            Style {
                fg: None,
                bg: None,
                ..s
            }
        }
    }
    fn fg(&self, c: Color) -> Style {
        self.s(Style::new().fg(c))
    }

    pub fn dim(&self) -> Style {
        Style::new().add_modifier(Modifier::DIM)
    }
    pub fn bold(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }
    pub fn accent(&self) -> Style {
        self.fg(Color::Cyan)
    }
    pub fn heading(&self, level: usize) -> Style {
        let b = Style::new().add_modifier(Modifier::BOLD);
        self.s(match level {
            1 => b.fg(Color::Magenta).add_modifier(Modifier::UNDERLINED),
            2 => b.fg(Color::Magenta),
            3 => b.fg(Color::Blue),
            _ => b,
        })
    }
    pub fn title(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }
    /// a wiki link; `exists`: its note or file is there (else it is made when followed)
    pub fn link(&self, exists: bool) -> Style {
        let s = self.fg(Color::Cyan).add_modifier(Modifier::UNDERLINED);
        if exists {
            s
        } else {
            s.add_modifier(Modifier::DIM)
        }
    }
    pub fn url(&self) -> Style {
        self.fg(Color::Blue).add_modifier(Modifier::UNDERLINED)
    }
    pub fn tag(&self) -> Style {
        self.fg(Color::Magenta)
    }
    pub fn code(&self) -> Style {
        self.fg(Color::Yellow)
    }
    /// A part of a script (`notes_script::highlight`), in its editor and where it is read.
    pub fn syntax(&self, kind: notes_script::highlight::Kind) -> Style {
        use notes_script::highlight::Kind;
        match kind {
            Kind::Keyword => self.fg(Color::Magenta),
            Kind::String => self.fg(Color::Green),
            Kind::Number | Kind::Decorator => self.fg(Color::Yellow),
            Kind::Comment => self.dim(),
            Kind::Def => self.fg(Color::Cyan).add_modifier(Modifier::BOLD),
        }
    }
    /// A part of a text file (`notes_core::content::code`): the colours of a script, by what
    /// the part is there.
    pub fn token(&self, token: notes_core::content::code::Token) -> Style {
        use notes_core::content::code::Token;
        use notes_script::highlight::Kind;
        self.syntax(match token {
            Token::Keyword => Kind::Keyword,
            Token::String => Kind::String,
            Token::Number => Kind::Number,
            Token::Comment => Kind::Comment,
            Token::Name => Kind::Def,
            Token::Meta => Kind::Decorator,
        })
    }
    pub fn mark(&self) -> Style {
        if self.color {
            Style::new().fg(Color::Black).bg(Color::Yellow)
        } else {
            Style::new().add_modifier(Modifier::REVERSED)
        }
    }
    pub fn strike(&self) -> Style {
        Style::new().add_modifier(Modifier::CROSSED_OUT | Modifier::DIM)
    }
    /// the link the user moved to (`n`/`N`), and the row selected in a list that has the focus
    pub fn selected(&self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }
    /// the row selected in a list without the focus
    pub fn selected_idle(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    }
    pub fn placeholder(&self) -> Style {
        self.fg(Color::Yellow).add_modifier(Modifier::DIM)
    }
    pub fn error(&self) -> Style {
        if self.color {
            Style::new()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        }
    }
    pub fn bar(&self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }
    /// A change git tells of a file, wherever those are shown (the file tree, the git panel,
    /// a diff): the name of the file in the colour of its kind. A renamed file is shown as a
    /// modified one: it is in the commit, and not as it is there. Without colours a name
    /// looks as every other, and is marked with a letter instead (`git_mark_letter`).
    pub fn git(&self, kind: notes_core::git::Kind) -> Style {
        use notes_core::git::Kind;
        self.fg(match kind {
            Kind::Added => Color::Green,
            Kind::Modified | Kind::Renamed => Color::Yellow,
            Kind::Deleted => Color::Red,
            Kind::Conflicted => Color::Magenta,
        })
    }
    /// How a file name is shown in a list of files (the file tree, the bookmarks), by what git
    /// knows of it (`Mark`): a change here as `git` shows it; a file a pull would change in
    /// cyan, one that is changed here as well in red.
    pub fn git_mark(&self, mark: notes_core::git::Mark) -> Style {
        use notes_core::git::Mark;
        match mark {
            Mark::Local(kind) => self.git(kind),
            Mark::Incoming => self.fg(Color::Cyan),
            Mark::Clash => self.fg(Color::Red),
        }
    }
    /// The letter that says what `git_mark` says with a colour, where there are none: a
    /// change's own, `↓` for a file a pull would change, `↕` for one changed on both sides.
    pub fn git_mark_letter(&self, mark: notes_core::git::Mark) -> Option<char> {
        use notes_core::git::Mark;
        (!self.color).then(|| match mark {
            Mark::Local(kind) => kind.letter(),
            Mark::Incoming => '↓',
            Mark::Clash => '↕',
        })
    }
    pub fn badge(&self) -> Style {
        self.fg(Color::Yellow).add_modifier(Modifier::DIM)
    }
    /// the bar and title of a callout of this kind
    pub fn callout(&self, kind: &str) -> Style {
        let c = match kind.to_lowercase().as_str() {
            "tip" | "hint" | "important" | "success" | "check" | "done" => Color::Green,
            "warning" | "caution" | "attention" | "question" | "help" | "faq" => Color::Yellow,
            "danger" | "error" | "bug" | "failure" | "fail" | "missing" => Color::Red,
            "example" => Color::Magenta,
            "quote" | "cite" => Color::Reset,
            _ => Color::Blue,
        };
        self.fg(c).add_modifier(Modifier::BOLD)
    }
}
