//! "Don't play this": tracks and artists the account keeps out of Flow and mixes
//! (Deezer's "Don't recommend", so its apps leave them out too). A ban shows at
//! once, goes to the player, and is sent to the source in the background; if the
//! source refuses, it's undone and the error shown.

use crate::model::{Ban, BanEntry, Banned, Error};
use crate::player::Cmd;
use crate::ui::app::App;
use crate::ui::load::Load;
use eframe::egui;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// Bans asked for together: those the source took, those it refused (with the
/// first error), and whether they were to be set or lifted.
struct Done {
    taken: Vec<BanEntry>,
    refused: Vec<BanEntry>,
    error: Option<Error>,
    banned: bool,
}

pub struct BanState {
    pub banned: Arc<Banned>,
    pub load: Load<Banned>,
    /// Changes made while the account's bans load, to lay over what arrives.
    since_load: Vec<(BanEntry, bool)>,
    done_tx: Sender<Done>,
    done: Receiver<Done>,
}

impl Default for BanState {
    fn default() -> Self {
        let (done_tx, done) = channel();
        Self { banned: Arc::default(), load: Load::default(), since_load: Vec::new(), done_tx, done }
    }
}

impl App {
    pub(in crate::ui) fn is_banned(&self, what: &Ban) -> bool {
        self.library.bans.banned.contains(what)
    }

    pub(in crate::ui) fn banned(&self) -> &Banned {
        &self.library.bans.banned
    }

    /// Tell the player what Flow leaves out.
    pub(in crate::ui) fn send_banned(&self) {
        self.player.send(Cmd::Banned(self.library.bans.banned.clone()));
    }

    /// Ban (or lift the ban on) `entries`: at once here and in the player (which
    /// moves on from the track playing if it's one), confirmed by the source in
    /// the background.
    pub(in crate::ui) fn set_banned(&mut self, entries: Vec<BanEntry>, banned: bool) {
        let Some(client) = self.client.clone().filter(|c| c.features().ban) else { return };
        let entries: Vec<BanEntry> = entries.into_iter().filter(|e| self.is_banned(&e.what) != banned).collect();
        if entries.is_empty() {
            return;
        }
        self.apply_bans(&entries, banned);
        if banned {
            self.player.send(Cmd::SkipBanned);
        }
        let tx = self.library.bans.done_tx.clone();
        self.jobs.run(move || {
            let mut done = Done { taken: Vec::new(), refused: Vec::new(), error: None, banned };
            for entry in entries {
                match client.set_banned(&entry.what, banned) {
                    Ok(()) => done.taken.push(entry),
                    Err(e) => {
                        done.error.get_or_insert(e);
                        done.refused.push(entry);
                    }
                }
            }
            let _ = tx.send(done);
        });
    }

    fn apply_bans(&mut self, entries: &[BanEntry], banned: bool) {
        let state = &mut self.library.bans;
        let all = Arc::make_mut(&mut state.banned);
        for entry in entries {
            all.set(entry.clone(), banned);
            if state.load.is_loading() {
                state.since_load.push((entry.clone(), banned));
            }
        }
        self.send_banned();
    }

    /// Take in the account's bans once loaded (with the changes made meanwhile on
    /// top), and the outcome of changes: confirm them, or undo those the source
    /// refused. An expired session goes to `failed`.
    pub(in crate::ui) fn poll_bans(&mut self, ctx: &egui::Context, failed: &mut Vec<Error>) {
        match self.library.bans.load.poll_take() {
            Some(Ok(mut banned)) => {
                for (entry, on) in self.library.bans.since_load.drain(..) {
                    banned.set(entry, on);
                }
                self.library.bans.banned = Arc::new(banned);
                self.send_banned();
            }
            Some(Err(e)) => {
                self.library.bans.since_load.clear();
                if e.is_session_expired() {
                    failed.push(e);
                } else {
                    log_warn!("loading what isn't played: {e}");
                }
            }
            None => {}
        }
        loop {
            let done = match self.library.bans.done.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return,
            };
            if !done.refused.is_empty() {
                self.apply_bans(&done.refused, !done.banned);
            }
            match done.error {
                Some(e) if e.is_session_expired() => failed.push(e),
                Some(e) => {
                    log_warn!("ban {:?}: {e}", done.refused);
                    self.toasts.error(ctx, format!("Couldn't update what isn't played: {e}"));
                }
                None => self.toasts.info(ctx, done_message(&done.taken, done.banned)),
            }
        }
    }
}

/// What a ban that went through did.
fn done_message(entries: &[BanEntry], banned: bool) -> String {
    match (entries, banned) {
        ([one], true) if matches!(one.what, Ban::Artist(_)) => format!("Won't play {}", one.title),
        ([_], true) => "Won't play this track".into(),
        (_, true) => format!("Won't play these {} tracks", entries.len()),
        ([one], false) => format!("Will play {} again", one.title),
        (_, false) => format!("Will play these {} again", entries.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackId;

    #[test]
    fn bans_that_went_through_say_so() {
        let track = |id: u64| BanEntry { what: Ban::Track(TrackId::from(id)), title: format!("T{id}"), subtitle: "A".into() };
        let artist = BanEntry { what: Ban::Artist("27".into()), title: "Oasis".into(), subtitle: String::new() };
        assert_eq!(done_message(std::slice::from_ref(&artist), true), "Won't play Oasis");
        assert_eq!(done_message(&[track(1)], true), "Won't play this track");
        assert_eq!(done_message(&[track(1), track(2)], true), "Won't play these 2 tracks");
        assert_eq!(done_message(&[track(1)], false), "Will play T1 again");
    }
}
