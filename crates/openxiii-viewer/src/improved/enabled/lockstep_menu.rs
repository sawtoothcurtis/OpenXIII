impl crate::App {
    fn set_lockstep_notice(&mut self, why: &str) {
        self.viewer.lobby_session = None;
        self.viewer.lockstep_notice = Some(lockstep_reason(why));
        self.lobby_stopped();
    }

    /// Once a frame: a reason waiting to be told (`lockstep_fail`), shown once the menus allow it.
    pub(crate) fn lockstep_notice_frame(&mut self) {
        if let Some(r) = self.viewer.lobby_return.clone() {
            if let Some(g) = self.game.as_mut() {
                if g.vm.lockstep_back_to_lobby(r.host, r.join) {
                    eprintln!("lobby: back to the host's lobby after the game ({})", if r.host { "hosting" } else { "joining" });
                    self.viewer.lobby_return = None;
                }
            }
        }
        if self.viewer.lockstep_back_to_coop {
            if let Some(g) = self.game.as_mut() {
                if g.vm.lockstep_reopen_coop_page() {
                    self.viewer.lockstep_back_to_coop = false;
                }
            }
        }
        let Some((reason, args)) = self.viewer.lockstep_notice.as_ref() else { return };
        if let Some(g) = self.game.as_mut() {
            if g.vm.lockstep_show_notice(*reason, args) {
                self.viewer.lockstep_notice = None;
            }
        }
    }

    /// See above (improved build: the added texts).
    pub(crate) fn lockstep_sign(&mut self, w: f32, h: f32) -> Vec<openxiii_vm::canvas::HudDraw> {
        use openxiii_vm::added_text::{text, Text};
        let meeting = self.lockstep_meeting.as_ref().map(|m| (m.guest && !m.meeting.met(), m.meeting.progress()));
        let waiting = self.lockstep.as_ref().is_some_and(|r| r.waiting > 0.25);
        // A difference between the two games is a tool for us, not a message for the players.
        let differ = crate::lockstep_play::differ_shown() && self.lockstep.as_ref().is_some_and(|r| r.reported);
        // The guest of a lobby waiting for the host's answer.
        let meeting = meeting.or_else(|| (self.lobby_watching() && self.viewer.lobby.screen.is_none()).then_some((true, (0, 0))));
        let Some(g) = self.game.as_mut() else { return Vec::new() };
        // This machine's own language (in a session the game's texts are the host's).
        let lang = g.vm.session.local_text_language.clone().unwrap_or_else(|| g.vm.text_language().to_string());
        let line = match meeting {
            Some((true, _)) => text(&lang, Text::LockstepJoining).to_string(),
            Some((false, (got, total))) if total > 0 => format!("{} {}%", text(&lang, Text::LockstepWaiting), got * 100 / total),
            Some(_) => text(&lang, Text::LockstepWaiting).to_string(),
            None if waiting => text(&lang, Text::LockstepWaiting).to_string(),
            None if differ => text(&lang, Text::LockstepDiffer).to_string(),
            None => return Vec::new(),
        };
        // Dots that move: the game is not frozen.
        let dots = (self.started.elapsed().as_millis() / 300 % 4) as usize;
        let line = format!("{}{}", line.trim_end_matches('.'), ".".repeat(dots));
        let scale = (h / 540.0).max(1.0);
        let (mut out, bottom) = sign_box(g, &line, w, h * 0.08, scale);
        // While meeting, how to give it up (Escape, the gamepad's back or Android's back).
        if meeting.is_some() {
            out.extend(sign_box(g, text(&lang, Text::LockstepCancelHint), w, bottom + 4.0 * scale, scale).0);
        }
        // The Wait / Quit choice Escape opened during the wait (lockstep_gone_key): the question,
        // then both answers, the chosen one between arrows.
        if let Some(choice) = self.lockstep_gone_choice {
            let mut y = bottom + 12.0 * scale;
            let (q, b) = sign_box(g, text(&lang, Text::LockstepGoneQuestion), w, y, scale);
            out.extend(q);
            y = b + 4.0 * scale;
            for (i, t) in [Text::LockstepKeepWaiting, Text::LockstepLeave].into_iter().enumerate() {
                let label = if i == choice { format!("> {} <", text(&lang, t)) } else { text(&lang, t).to_string() };
                let (o, b) = sign_box(g, &label, w, y, scale);
                out.extend(o);
                y = b + 4.0 * scale;
            }
        }
        out
    }

    /// The gamepad buttons down now (skipping the New game video of a met session).
    pub(crate) fn lockstep_pad_buttons(&mut self) -> u32 {
        self.recap_pad_buttons()
    }

    fn note_departing_player(&mut self, by: Option<usize>, local: Option<usize>) {
        // A game that came from the lobby: both players go back to the host's lobby, still
        // together, whoever left it (the host chooses the next game, the guest watches).
        if let Some(r) = self.viewer.lobby_session.take() {
            self.viewer.lobby_return = Some(r);
            return;
        }
        if by.is_some() && local.is_some() && by != local {
            self.viewer.lockstep_notice = Some((openxiii_vm::added_text::Text::LockstepOtherLeft, Vec::new()));
        }
        // This player's own choice: back on the Co-op page, without a message, as after a
        // split-screen game (local_play.rs, reopen_coop_after_split_screen).
        if by.is_some() && by == local {
            self.viewer.lockstep_back_to_coop = true;
        }
    }
}

/// The waiting sign: the text on a dark box, centred across `w`, from height `y0`; its bottom.
fn sign_box(g: &mut game::Game, line: &str, w: f32, y0: f32, scale: f32) -> (Vec<openxiii_vm::canvas::HudDraw>, f32) {
    let (mut glyphs, tw, th) = g.vm.free_text("XIIIFonts.PoliceF16", 0.0, 0.0, line, [255, 255, 255, 255]);
    let (bw, bh) = (tw * scale + 24.0, th * scale + 16.0);
    let x0 = (w - bw) * 0.5;
    let mut out = vec![openxiii_vm::canvas::HudDraw::Tile {
        x1: x0,
        y1: y0,
        x2: x0 + bw,
        y2: y0 + bh,
        uv: [0.0, 0.0, 1.0, 1.0],
        material: std::sync::Arc::from("Engine.WhiteSquareTexture"),
        color: [0, 0, 0, 170],
        point: false,
        enlarged: false,
        glyph: false,
    }];
    for d in glyphs.iter_mut() {
        if let openxiii_vm::canvas::HudDraw::Tile { x1, y1, x2, y2, enlarged, .. } = d {
            *x1 = x0 + 12.0 + *x1 * scale;
            *x2 = x0 + 12.0 + *x2 * scale;
            *y1 = y0 + 8.0 + *y1 * scale;
            *y2 = y0 + 8.0 + *y2 * scale;
            *enlarged = scale > 1.0;
        }
    }
    out.extend(glyphs);
    (out, y0 + bh)
}

/// The on-screen reason for the session's own reasons (Meeting, lockstep_travel, lockstep_steps),
/// with the names it gives (a level and its mod, the mods that differ).
fn lockstep_reason(why: &str) -> (openxiii_vm::added_text::Text, Vec<String>) {
    use openxiii_vm::added_text::Text;
    let w = why.to_ascii_lowercase();
    // "other level: <map> (mod <folder>)" (lockstep_play.rs, other_level).
    if let Some((map, folder)) = why.split_once("other level: ").and_then(|(_, r)| r.split_once(" (mod ")) {
        return (Text::LockstepOtherLevel, vec![map.to_string(), folder.trim_end_matches(')').to_string()]);
    }
    let text = if w.contains("no guest came") {
        Text::LockstepNoGuest
    } else if w.contains("does not answer") {
        Text::LockstepNoHost
    } else if w.contains("other game version") {
        Text::LockstepOtherVersion
    } else if w.contains("other game files") {
        // The parts the host found different ("differ: code, sounds, mods; mods: a, b; …"): one
        // alone is named, and the mods by their folders.
        let field = |key: &str| -> Vec<String> { why.split_once(key).and_then(|(_, r)| r.split(';').next()).map(|l| l.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default() };
        let differ = field("differ: ");
        let mods = field("; mods: ");
        match differ.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["version"] => Text::LockstepOtherVersion,
            ["code"] => Text::LockstepOtherCode,
            ["sounds"] => Text::LockstepOtherSounds,
            ["mods"] if !mods.is_empty() => return (Text::LockstepOtherModsNamed, vec![mods.join(", ")]),
            ["mods"] => Text::LockstepOtherMods,
            _ => Text::LockstepOtherFiles,
        }
    } else if w.contains(openxiii_vm::lockstep_texts::TEXTS_DIFFER) {
        Text::LockstepOtherTexts
    } else if w.contains("map") {
        Text::LockstepOtherMap
    } else if w.contains("language") {
        Text::LockstepLanguage
    } else if w.contains("address is not valid") {
        Text::LockstepBadAddress
    } else if w.starts_with("port ") || w.contains("10048") || w.contains("in use") {
        Text::LockstepPortBusy
    } else if w.contains("other player left") {
        Text::LockstepOtherLeft
    } else if w.contains("went apart") {
        Text::LockstepApart
    } else if w.contains("stopped answering") {
        Text::LockstepLinkLost
    } else {
        Text::LockstepFailed
    };
    (text, Vec::new())
}

fn character_selection_travel(url: &mut openxiii_vm::travel::Url) -> bool {
    if url.has_option(openxiii_vm::character_screen::SCREEN_OPTION) {
        url.options.retain(|o| {
            let key = o.split('=').next().unwrap_or("");
            !key.eq_ignore_ascii_case("Listen") && !key.eq_ignore_ascii_case("Port")
        });
        return true;
    }

    false
}

/// This machine's Enhancements, as a lockstep profile entry (profile/Enhancements).
fn local_enhancements_profile_value() -> String {
    openxiii_vm::enhancements::profile_text(&openxiii_vm::enhancements::local())
}

fn local_graphics_profile_value() -> &'static str {
    if openxiii_vm::video_settings::graphics_enhanced_local() {
        "1"
    } else {
        "0"
    }
}

/// A co-op host waiting for its guest is listed on the Join page of the other machines
/// (lockstep_find.rs): its player's co-op name and its map.
fn list_coop_host(meeting: &mut Meeting, vm: &mut Vm, map: &str) {
    meeting.list_as(&vm.coop_chat_name(), map);
}

/// This build and the checksum of its game files and mods, as a host's meeting compares them
/// (the Join page's list of the games found on the network).
pub(crate) fn own_game(game: &std::path::Path) -> (String, u64) {
    (BUILD_ID.to_string(), DataParts::read(game, &mods_in_use(game).common).checksum())
}

#[cfg(test)]
mod reason_tests {
    use openxiii_vm::added_text::Text;

    /// The reasons that name things give their names to the message: a level and its mod, the
    /// mods that differ.
    #[test]
    fn reasons_with_names() {
        let (t, a) = super::lockstep_reason("other level: bar01 (mod barfight)");
        assert_eq!((t, a), (Text::LockstepOtherLevel, vec!["bar01".to_string(), "barfight".to_string()]));
        let (t, a) = super::lockstep_reason("refused by the host: other game files or mods (differ: mods; mods: blaster, shared; host x, guest y)");
        assert_eq!((t, a), (Text::LockstepOtherModsNamed, vec!["blaster, shared".to_string()]));
        assert_eq!(super::lockstep_reason("refused by the host: other game files or mods (differ: sounds; host x, guest y)").0, Text::LockstepOtherSounds);
        assert_eq!(super::lockstep_reason("refused by the host: the game's texts are modified on one machine: the English texts differ in what the game reads (speakers, number of lines, empty texts)").0, Text::LockstepOtherTexts);
        assert_eq!(super::lockstep_reason("refused by the host: other game files or mods (differ: code, mods; mods: a; host x, guest y)").0, Text::LockstepOtherFiles);
        assert_eq!(super::lockstep_reason("the host's map is not the same as this one").0, Text::LockstepOtherMap);
    }
}
