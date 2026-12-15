//! Android: the multiplayer chat line's All / Team switch (TextKeyboard.java). Console.Talk opens
//! the console's line with "Say ", Console.TeamTalk with "TeamSay "; the switch gives the open
//! line the other prefix and keeps what was typed after it.

const SAY: &str = "Say ";
const TEAM_SAY: &str = "TeamSay ";

/// A chat line (opened by Talk or TeamTalk): the keyboard bar recalls no earlier lines for it.
pub(crate) fn is_chat(line: &str) -> bool {
    line.starts_with(SAY) || line.starts_with(TEAM_SAY)
}

/// The chat line `line` said to the team (`team`) or to everyone; None when it is not a chat
/// line (another console command) or already has that prefix.
pub(crate) fn switched(line: &str, team: bool) -> Option<String> {
    let rest = line.strip_prefix(TEAM_SAY).or_else(|| line.strip_prefix(SAY))?;
    let next = format!("{}{rest}", if team { TEAM_SAY } else { SAY });
    (next != line).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::{is_chat, switched};

    #[test]
    fn switches_prefix_and_keeps_the_text() {
        assert_eq!(switched("Say salut", true).as_deref(), Some("TeamSay salut"));
        assert_eq!(switched("TeamSay salut", false).as_deref(), Some("Say salut"));
        assert_eq!(switched("Say ", true).as_deref(), Some("TeamSay "));
        // Text that itself starts like a prefix is left as typed.
        assert_eq!(switched("Say Say hi", true).as_deref(), Some("TeamSay Say hi"));
    }

    #[test]
    fn chat_lines_are_told_apart() {
        assert!(is_chat("Say "));
        assert!(is_chat("TeamSay salut"));
        assert!(!is_chat(""));
        assert!(!is_chat("god"));
        assert!(!is_chat("Sayx"));
        assert!(!is_chat("say hi"));
    }

    #[test]
    fn leaves_other_lines() {
        assert_eq!(switched("Say salut", false), None);
        assert_eq!(switched("TeamSay x", true), None);
        assert_eq!(switched("god", true), None);
        assert_eq!(switched("", true), None);
        assert_eq!(switched("Sayx", true), None);
    }
}
