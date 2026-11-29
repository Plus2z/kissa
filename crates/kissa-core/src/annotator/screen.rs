//! Virtual screen buffer for command outputs using vt100 parser.
//!
//! Provides strict separation between committed scrollback history (lines that
//! have scrolled off the top of the terminal viewport) and the active live region
//! (lines within the current viewport being updated in place).

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct CellStyle {
    fg: vt100::Color,
    bg: vt100::Color,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    inverse: bool,
}

impl CellStyle {
    fn from_cell(cell: &vt100::Cell) -> Self {
        Self {
            fg: cell.fgcolor(),
            bg: cell.bgcolor(),
            bold: cell.bold(),
            dim: cell.dim(),
            italic: cell.italic(),
            underline: cell.underline(),
            inverse: cell.inverse(),
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn write_sgr_diff(&self, prev: &Self, out: &mut String) {
        if self == prev {
            return;
        }
        if self.is_default() {
            out.push_str("\x1b[0m");
            return;
        }

        let mut params: Vec<String> = Vec::new();

        if (self.bold, self.dim) != (prev.bold, prev.dim) {
            match (self.bold, self.dim) {
                (false, false) => params.push("22".to_string()),
                (true, false) => {
                    if prev.dim {
                        params.push("22".to_string());
                    }
                    params.push("1".to_string());
                }
                (false, true) => {
                    if prev.bold {
                        params.push("22".to_string());
                    }
                    params.push("2".to_string());
                }
                (true, true) => {
                    params.push("1".to_string());
                    params.push("2".to_string());
                }
            }
        }

        if self.italic != prev.italic {
            params.push(if self.italic { "3" } else { "23" }.to_string());
        }
        if self.underline != prev.underline {
            params.push(if self.underline { "4" } else { "24" }.to_string());
        }
        if self.inverse != prev.inverse {
            params.push(if self.inverse { "7" } else { "27" }.to_string());
        }

        if self.fg != prev.fg {
            match self.fg {
                vt100::Color::Default => params.push("39".to_string()),
                vt100::Color::Idx(n @ 0..=7) => params.push((30 + n).to_string()),
                vt100::Color::Idx(n @ 8..=15) => params.push((90 + (n - 8)).to_string()),
                vt100::Color::Idx(n) => params.push(format!("38;5;{}", n)),
                vt100::Color::Rgb(r, g, b) => params.push(format!("38;2;{};{};{}", r, g, b)),
            }
        }

        if self.bg != prev.bg {
            match self.bg {
                vt100::Color::Default => params.push("49".to_string()),
                vt100::Color::Idx(n @ 0..=7) => params.push((40 + n).to_string()),
                vt100::Color::Idx(n @ 8..=15) => params.push((100 + (n - 8)).to_string()),
                vt100::Color::Idx(n) => params.push(format!("48;5;{}", n)),
                vt100::Color::Rgb(r, g, b) => params.push(format!("48;2;{};{};{}", r, g, b)),
            }
        }

        if !params.is_empty() {
            out.push_str("\x1b[");
            out.push_str(&params.join(";"));
            out.push('m');
        }
    }
}

fn render_row_sgr(screen: &vt100::Screen, row: u16, cols: u16) -> String {
    let mut last_col: Option<u16> = None;
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else {
            continue;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        if cell.has_contents()
            && (cell.contents() != " "
                || cell.bgcolor() != vt100::Color::Default
                || cell.inverse()
                || cell.underline())
        {
            last_col = Some(col);
        }
    }

    let Some(last_col) = last_col else {
        return String::new();
    };

    let mut out = String::new();
    let mut prev_style = CellStyle::default();

    for col in 0..=last_col {
        let Some(cell) = screen.cell(row, col) else {
            CellStyle::default().write_sgr_diff(&prev_style, &mut out);
            prev_style = CellStyle::default();
            out.push(' ');
            continue;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        if cell.has_contents() {
            let style = CellStyle::from_cell(cell);
            style.write_sgr_diff(&prev_style, &mut out);
            prev_style = style;
            out.push_str(cell.contents());
        } else {
            let style = CellStyle::default();
            style.write_sgr_diff(&prev_style, &mut out);
            prev_style = style;
            out.push(' ');
        }
    }

    if !prev_style.is_default() {
        out.push_str("\x1b[0m");
    }

    out
}

fn parse_u8_clamped(s: &str) -> u8 {
    s.parse::<u16>().unwrap_or(0).min(255) as u8
}

/// Normalizes ITU T.416 colon-separated SGR subparameters (e.g. `38:2::r:g:b`, `4:3`)
/// into semicolon-separated SGR parameters supported by `vt100`.
fn normalize_colon_sgr_params(params_str: &str) -> String {
    let mut out = Vec::new();
    for seg in params_str.split(';') {
        if !seg.contains(':') {
            out.push(seg.to_string());
            continue;
        }
        let sub: Vec<&str> = seg.split(':').collect();
        let head = sub.first().copied().unwrap_or("");
        if (head == "38" || head == "48") && sub.get(1).copied() == Some("2") {
            if sub.len() >= 6 {
                let r = parse_u8_clamped(sub[3]);
                let g = parse_u8_clamped(sub[4]);
                let b = parse_u8_clamped(sub[5]);
                out.push(format!("{};2;{};{};{}", head, r, g, b));
            } else if sub.len() == 5 {
                let r = parse_u8_clamped(sub[2]);
                let g = parse_u8_clamped(sub[3]);
                let b = parse_u8_clamped(sub[4]);
                out.push(format!("{};2;{};{};{}", head, r, g, b));
            }
        } else if (head == "38" || head == "48") && sub.get(1).copied() == Some("5") && sub.len() >= 3 {
            let idx = parse_u8_clamped(sub[2]);
            out.push(format!("{};5;{}", head, idx));
        } else if head == "4" {
            if sub.get(1).copied().unwrap_or("") == "0" {
                out.push("24".to_string());
            } else {
                out.push("4".to_string());
            }
        } else if head == "58" {
            // Underline color is unsupported by vt100; drop so adjacent params keep working.
        } else if !head.is_empty() {
            out.push(head.to_string());
        }
    }
    out.join(";")
}

pub struct CommandScreen {
    parser: vt100::Parser,
    committed_lines: Vec<String>,
    committed_scrollback: usize,
    pending_esc: Vec<u8>,
    rows: u16,
    cols: u16,
}

impl CommandScreen {
    pub fn new(rows: u16, cols: u16) -> Self {
        let rows = if rows == 0 { 24 } else { rows };
        let cols = if cols == 0 { 100 } else { cols };
        Self {
            parser: vt100::Parser::new(rows, cols, 20_000),
            committed_lines: Vec::new(),
            committed_scrollback: 0,
            pending_esc: Vec::new(),
            rows,
            cols,
        }
    }

    /// Feeds incoming terminal output bytes into the virtual screen.
    pub fn process(&mut self, data: &[u8]) {
        if self.pending_esc.is_empty() && !data.contains(&0x1b) {
            self.parser.process(data);
        } else {
            let normalized = self.normalize_sgr_chunk(data);
            if !normalized.is_empty() {
                self.parser.process(&normalized);
            }
        }
        self.drain_scrollback();
    }

    fn normalize_sgr_chunk(&mut self, data: &[u8]) -> Vec<u8> {
        let pending = std::mem::take(&mut self.pending_esc);
        let combined: Vec<u8>;
        let input: &[u8] = if pending.is_empty() {
            data
        } else {
            combined = [pending.as_slice(), data].concat();
            &combined
        };

        let mut out = Vec::with_capacity(input.len());
        let mut i = 0;
        while i < input.len() {
            if input[i] != 0x1b {
                let next_esc = input[i..]
                    .iter()
                    .position(|&b| b == 0x1b)
                    .map_or(input.len(), |pos| i + pos);
                out.extend_from_slice(&input[i..next_esc]);
                i = next_esc;
                continue;
            }

            if i + 1 == input.len() {
                self.pending_esc.extend_from_slice(&input[i..]);
                break;
            }

            if input[i + 1] != b'[' {
                out.push(0x1b);
                i += 1;
                continue;
            }

            let mut j = i + 2;
            while j < input.len() && matches!(input[j], b'0'..=b'9' | b';' | b':') {
                j += 1;
            }

            if j == input.len() {
                if j - i <= 128 {
                    self.pending_esc.extend_from_slice(&input[i..]);
                } else {
                    out.extend_from_slice(&input[i..j]);
                }
                break;
            }

            if input[j] == b'm' {
                let param_bytes = &input[i + 2..j];
                if param_bytes.contains(&b':') {
                    if let Ok(params_str) = std::str::from_utf8(param_bytes) {
                        let norm = normalize_colon_sgr_params(params_str);
                        out.extend_from_slice(b"\x1b[");
                        out.extend_from_slice(norm.as_bytes());
                        out.push(b'm');
                    } else {
                        out.extend_from_slice(&input[i..=j]);
                    }
                } else {
                    out.extend_from_slice(&input[i..=j]);
                }
                i = j + 1;
            } else {
                out.extend_from_slice(&input[i..=j]);
                i = j + 1;
            }
        }

        out
    }

    fn drain_scrollback(&mut self) {
        let cols = self.cols;
        let screen = self.parser.screen_mut();
        screen.set_scrollback(usize::MAX);
        let total = screen.scrollback();
        if total > self.committed_scrollback {
            let new_count = total - self.committed_scrollback;
            for offset in (1..=new_count).rev() {
                screen.set_scrollback(offset);
                let row_str = render_row_sgr(screen, 0, cols);
                self.committed_lines.push(row_str);
            }
            self.committed_scrollback = total;
        }
        screen.set_scrollback(0);
    }

    /// Returns the lines within the active viewport, with trailing empty lines trimmed.
    pub fn live_lines(&self) -> Vec<String> {
        let cols = self.cols;
        let screen = self.parser.screen();
        let mut lines: Vec<String> = (0..self.rows)
            .map(|r| render_row_sgr(screen, r, cols))
            .collect();

        // Trim trailing empty lines
        while let Some(last) = lines.last() {
            if last.is_empty() {
                lines.pop();
            } else {
                break;
            }
        }
        lines
    }

    /// Returns the live viewport string if there are non-empty live lines.
    pub fn live_text(&self) -> Option<String> {
        let lines = self.live_lines();
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    /// Returns all committed history lines as a single string.
    pub fn committed_text(&self) -> String {
        self.committed_lines.join("\n")
    }

    /// Returns the full text (committed history + active live lines).
    pub fn full_text(&self) -> String {
        let live = self.live_text();
        let committed = self.committed_text();
        match (committed.is_empty(), live.as_deref()) {
            (true, None) => String::new(),
            (false, None) => committed,
            (true, Some(l)) => l.to_string(),
            (false, Some(l)) => format!("{}\n{}", committed, l),
        }
    }

    /// Finalizes the command output: flushes the current live viewport into the committed
    /// history and returns the combined full text.
    pub fn flush_final(&mut self) -> String {
        if !self.pending_esc.is_empty() {
            let pending = std::mem::take(&mut self.pending_esc);
            self.parser.process(&pending);
        }
        self.drain_scrollback();
        let live = self.live_lines();
        for line in live {
            self.committed_lines.push(line);
        }
        self.committed_text()
    }

    /// Returns the text of the line where the cursor is currently located.
    /// Useful for accurate password prompt and confirmation prompt detection.
    pub fn cursor_line(&self) -> String {
        let screen = self.parser.screen();
        let (row, _) = screen.cursor_position();
        screen
            .rows(0, self.cols)
            .nth(usize::from(row))
            .map(|r| r.trim_end().to_string())
            .unwrap_or_default()
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_screen_basic_output() {
        let mut screen = CommandScreen::new(5, 80);
        screen.process(b"hello world\r\nline 2\r\n");
        assert_eq!(screen.committed_text(), "");
        let live = screen.live_lines();
        assert_eq!(live, vec!["hello world", "line 2"]);
        assert_eq!(screen.full_text(), "hello world\nline 2");
    }

    #[test]
    fn test_screen_multiline_progress_overwrite() {
        let mut screen = CommandScreen::new(5, 80);
        // Initial setup
        screen.process(b"Downloading packages:\r\n");
        // Frame 1
        screen.process(b"[ 1/2] pkg-a   10%\r\n[ 2/2] pkg-b   20%\r\n");
        let live1 = screen.live_lines();
        assert_eq!(live1.len(), 3);
        assert!(live1[1].contains("10%"));

        // Frame 2: move cursor up 2 rows, clear lines, and rewrite
        screen.process(b"\x1b[2A\x1b[2K[ 1/2] pkg-a  100%\r\n\x1b[2K[ 2/2] pkg-b  100%\r\n");
        let live2 = screen.live_lines();
        assert_eq!(live2.len(), 3);
        assert!(live2[1].contains("100%"));
        assert!(!live2[1].contains("10%"));

        // Committed history should be empty (nothing scrolled off yet)
        assert_eq!(screen.committed_text(), "");

        // Flush final
        let final_text = screen.flush_final();
        assert!(final_text.contains("Downloading packages:"));
        assert!(final_text.contains("[ 1/2] pkg-a  100%"));
        assert!(!final_text.contains("10%"));
    }

    #[test]
    fn test_screen_scrollback_commit() {
        let mut screen = CommandScreen::new(4, 80);
        for i in 1..=6 {
            screen.process(format!("line {}\r\n", i).as_bytes());
        }

        // Lines 1, 2, 3 have scrolled into committed history (since trailing newline moved cursor to row 4)
        let committed = screen.committed_text();
        assert!(committed.contains("line 1"));
        assert!(committed.contains("line 2"));
        assert!(committed.contains("line 3"));

        let live = screen.live_lines();
        assert_eq!(live, vec!["line 4", "line 5", "line 6"]);

        let full = screen.flush_final();
        assert_eq!(full, "line 1\nline 2\nline 3\nline 4\nline 5\nline 6");
    }

    #[test]
    fn test_screen_cursor_line_prompt() {
        let mut screen = CommandScreen::new(10, 80);
        screen.process(b"[sudo] password for user: ");
        let prompt_line = screen.cursor_line();
        assert_eq!(prompt_line, "[sudo] password for user:");
    }

    #[test]
    fn test_screen_no_non_sgr_escapes_for_tabs_and_cursor_forward() {
        let mut screen = CommandScreen::new(6, 80);
        screen.process(b"col1\tcol2\r\nleft\x1b[10Cright\r\n   \r\n");
        let live = screen.live_lines();
        assert_eq!(live.len(), 2);
        assert_eq!(live[0], "col1    col2");
        assert_eq!(live[1], "left          right");
        for line in &live {
            assert!(!line.contains('\x1b'));
            assert!(!line.contains('\x08'));
        }
    }

    #[test]
    fn test_screen_row_trailing_sgr_reset_and_no_bleed() {
        let mut screen = CommandScreen::new(3, 80);
        // Simulate a row that ends while color is active, then reset before the next row
        // (rows_formatted() omitted both trailing and leading resets, causing bleed when joined by \n)
        screen.process(b"\x1b[32mgreen\r\n\x1b[0mplain\r\n\x1b[31mscrolled\r\n\x1b[0mnext\r\n");
        let committed = screen.committed_text();
        assert_eq!(committed, "\x1b[32mgreen\x1b[0m\nplain");

        let live = screen.live_lines();
        assert_eq!(live, vec!["\x1b[31mscrolled\x1b[0m", "next"]);
    }

    #[test]
    fn test_screen_wide_chars_and_colored_bg_spaces() {
        let mut screen = CommandScreen::new(5, 80);
        screen.process("中文🚀ok\r\n\x1b[42m   \x1b[0m\r\n".as_bytes());
        let live = screen.live_lines();
        assert_eq!(live.len(), 2);
        assert_eq!(live[0], "中文🚀ok");
        assert_eq!(live[1], "\x1b[42m   \x1b[0m");
    }

    #[test]
    fn test_screen_colon_truecolor_and_sgr_subparams() {
        let mut screen = CommandScreen::new(10, 120);
        screen.process(b"\x1b[38:2::255:128:0mfg6\x1b[0m\r\n");
        screen.process(b"\x1b[48:2::10:20:30mbg6\x1b[0m\r\n");
        screen.process(b"\x1b[38:2:255:128:0mfg5\x1b[0m\r\n");
        screen.process(b"\x1b[38:5:196midx\x1b[0m\r\n");
        screen.process(b"\x1b[1;38:2::12:34:56;4:3mcombo\x1b[4:0mplain\x1b[0m\r\n");
        screen.process(b"\x1b[58:2::255:0:0;38:2::1:2:3mulcolor\x1b[0m\r\n");
        screen.process(b"\x1b[38;2;100;150;200msemi\x1b[0m\r\n");

        let live = screen.live_lines();
        assert_eq!(live[0], "\x1b[38;2;255;128;0mfg6\x1b[0m");
        assert_eq!(live[1], "\x1b[48;2;10;20;30mbg6\x1b[0m");
        assert_eq!(live[2], "\x1b[38;2;255;128;0mfg5\x1b[0m");
        assert_eq!(live[3], "\x1b[38;5;196midx\x1b[0m");
        assert_eq!(
            live[4],
            "\x1b[1;4;38;2;12;34;56mcombo\x1b[24mplain\x1b[0m"
        );
        assert_eq!(live[5], "\x1b[38;2;1;2;3mulcolor\x1b[0m");
        assert_eq!(live[6], "\x1b[38;2;100;150;200msemi\x1b[0m");
    }

    #[test]
    fn test_screen_colon_sgr_split_across_chunks() {
        let mut screen = CommandScreen::new(5, 80);
        screen.process(b"\x1b[38:2::255:");
        screen.process(b"128:0morange\x1b[0m\r\n");
        screen.process(b"\x1b");
        screen.process(b"[38:2::1:2:3mok\x1b[0m\r\n");

        let live = screen.live_lines();
        assert_eq!(live[0], "\x1b[38;2;255;128;0morange\x1b[0m");
        assert_eq!(live[1], "\x1b[38;2;1;2;3mok\x1b[0m");
    }
}
