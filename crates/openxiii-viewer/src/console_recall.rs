//! Android: the lines typed in the game's console, most recent first, for the recall buttons
//! shown with the touch console (TextKeyboard.java). They are read from the console's own
//! history (Engine.Console's History ring, HistoryTop / HistoryBot), so nothing is stored twice
//! and the recalled lines are the ones the game's Up / Down keys would give.

/// Lines offered for recall: few enough for one row of buttons above the phone's keyboard.
pub(crate) const RECALLED: usize = 5;

/// The last `n` distinct lines of the ring `history` (Engine.Console: the next line goes at
/// `top`, `bot` is the oldest line kept, -1 while nothing was typed), most recent first. The
/// console's commands ignore case: "GOD" after "god" is the same line.
pub(crate) fn recent(history: &[String], top: i32, bot: i32, n: usize) -> Vec<String> {
    let len = history.len();
    let mut out: Vec<String> = Vec::new();
    if len == 0 || bot < 0 || n == 0 {
        return out;
    }
    let top = top.rem_euclid(len as i32) as usize;
    let bot = bot.rem_euclid(len as i32) as usize;
    // Lines kept: bot … top - 1 around the ring (Console bumps bot when top reaches it).
    let count = match (top + len - bot) % len {
        0 => len,
        c => c,
    };
    for i in 1..=count {
        let line = history[(top + len - i) % len].trim();
        if line.is_empty() || out.iter().any(|o| o.eq_ignore_ascii_case(line)) {
            continue;
        }
        out.push(line.to_string());
        if out.len() == n {
            break;
        }
    }
    out
}

/// An open chat line of network co-op (its lobby and its game) for the touch console: its text
/// and no line to recall. A chat proposes nothing: the player writes what they want (its lines
/// stay in the line's own history, for the Up / Down keys of a keyboard).
pub(crate) fn chat_state(line: &openxiii_vm::lockstep_chat::ChatLine) -> (String, Vec<String>) {
    (line.typed.clone(), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Engine.Console.Typing.KeyEvent's Enter: the line stored in the ring of 16.
    fn typed(ring: &mut [String; 16], top: &mut i32, bot: &mut i32, line: &str) {
        ring[*top as usize] = line.to_string();
        *top = (*top + 1) % 16;
        if *bot == -1 || *bot == *top {
            *bot = (*bot + 1) % 16;
        }
    }

    #[test]
    fn nothing_typed_gives_nothing() {
        let ring: [String; 16] = Default::default();
        assert!(recent(&ring, 0, -1, RECALLED).is_empty());
    }

    #[test]
    fn most_recent_first() {
        let (mut ring, mut top, mut bot): ([String; 16], i32, i32) = (Default::default(), 0, -1);
        for l in ["god", "fly", "walk"] {
            typed(&mut ring, &mut top, &mut bot, l);
        }
        assert_eq!(recent(&ring, top, bot, RECALLED), ["walk", "fly", "god"]);
    }

    #[test]
    fn repeated_lines_once_ignoring_case() {
        let (mut ring, mut top, mut bot): ([String; 16], i32, i32) = (Default::default(), 0, -1);
        for l in ["god", "fly", "GOD", "god ", "allammo"] {
            typed(&mut ring, &mut top, &mut bot, l);
        }
        assert_eq!(recent(&ring, top, bot, RECALLED), ["allammo", "god", "fly"]);
    }

    #[test]
    fn at_most_n_lines() {
        let (mut ring, mut top, mut bot): ([String; 16], i32, i32) = (Default::default(), 0, -1);
        for i in 0..8 {
            typed(&mut ring, &mut top, &mut bot, &format!("c{i}"));
        }
        assert_eq!(recent(&ring, top, bot, 3), ["c7", "c6", "c5"]);
    }

    #[test]
    fn full_ring_drops_the_oldest() {
        let (mut ring, mut top, mut bot): ([String; 16], i32, i32) = (Default::default(), 0, -1);
        for i in 0..20 {
            typed(&mut ring, &mut top, &mut bot, &format!("c{i}"));
        }
        let all = recent(&ring, top, bot, 16);
        // The console keeps 15 lines of a full ring (one slot separates top from bot).
        assert_eq!(all.len(), 15);
        assert_eq!(all.first().map(String::as_str), Some("c19"));
        assert_eq!(all.last().map(String::as_str), Some("c5"));
    }

    #[test]
    fn a_chat_line_proposes_no_earlier_message() {
        let mut line = openxiii_vm::lockstep_chat::ChatLine::default();
        for word in ["hello", "follow me", "wait"] {
            line.open_from_panel();
            for b in word.bytes() {
                line.key_type(b);
            }
            line.key_event(13, 1);
        }
        let (history, top, bot) = line.recent();
        assert!(!recent(history, top, bot, RECALLED).is_empty(), "the line keeps what was sent");
        line.open_from_panel();
        for b in "ok".bytes() {
            line.key_type(b);
        }
        assert_eq!(chat_state(&line), ("Say ok".to_string(), Vec::<String>::new()));
    }
}
