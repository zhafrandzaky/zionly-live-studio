//! Kejadian selama LIVE dan ringkasannya, terlepas dari cara kejadian itu didapat.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// Penonton. Nama tampilan bisa diganti kapan saja, sedangkan nama akun tetap.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    /// Nama akun tanpa `@`. Kosong bila sambungan tidak membawanya.
    pub handle: String,
}

impl Person {
    /// Yang membedakan seorang penonton dari yang lain.
    fn key(&self) -> &str {
        if self.handle.is_empty() { &self.name } else { &self.handle }
    }
    pub fn is(&self, other: &Self) -> bool {
        if self.handle.is_empty() || other.handle.is_empty() { self.name == other.name } else { self.handle == other.handle }
    }
}

impl From<&str> for Person {
    fn from(name: &str) -> Self {
        Self { name: name.into(), handle: String::new() }
    }
}

/// Kedudukan seorang penonton di TikTok.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Standing {
    Muted,
    Blocked,
    Moderator,
}

/// Penonton yang dibisukan, diblokir, atau dijadikan moderator.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Record {
    pub who: Person,
    pub standing: Standing,
    /// Kapan bisunya berakhir, dalam milidetik sejak 1970, bila diketahui.
    pub until_ms: Option<u64>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum LiveEvent {
    Chat {
        user: Person,
        text: String,
    },
    /// `streak` menandai rangkaian gift yang sama. `finished` = jumlahnya sudah final.
    Gift {
        user: Person,
        name: String,
        count: u32,
        diamonds_each: u32,
        streak: String,
        finished: bool,
    },
    Follow {
        user: Person,
    },
    Share {
        user: Person,
    },
    Like {
        user: Person,
        count: u32,
        total: Option<u64>,
    },
    Join {
        user: Person,
    },
    Viewers {
        now: u32,
    },
    Ended,
}

impl LiveEvent {
    pub fn user(&self) -> Option<&Person> {
        match self {
            Self::Chat { user, .. }
            | Self::Gift { user, .. }
            | Self::Follow { user }
            | Self::Share { user }
            | Self::Like { user, .. }
            | Self::Join { user } => Some(user),
            Self::Viewers { .. } | Self::Ended => None,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum FeedStatus {
    Off,
    Connecting,
    Connected,
    Failed(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub seq: u64,
    pub at_ms: u64,
    pub event: LiveEvent,
    /// Kejadian uji dari tombol di aplikasi, bukan dari penonton.
    pub test: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Totals {
    pub viewers: u32,
    pub likes: u64,
    pub follows: u32,
    pub diamonds: u64,
    pub peak: u32,
}

/// Polling lewat chat. Satu orang satu suara; suara terakhir yang dihitung.
#[derive(Default, Debug)]
pub struct Poll {
    pub open: bool,
    pub options: usize,
    votes: HashMap<String, usize>,
}

impl Poll {
    pub fn start(&mut self, options: usize) {
        *self = Self { open: true, options, votes: HashMap::new() };
    }
    pub fn counts(&self) -> Vec<u32> {
        let mut c = vec![0; self.options];
        for v in self.votes.values() {
            c[*v] += 1;
        }
        c
    }
    fn vote(&mut self, user: &str, text: &str) {
        if let Ok(n) = text.trim().parse::<usize>()
            && self.open
            && (1..=self.options).contains(&n)
        {
            self.votes.insert(user.to_owned(), n - 1);
        }
    }
}

/// Keadaan panel LIVE: baris terbaru, jumlah, dan antrean alert.
#[derive(Debug)]
pub struct Feed {
    pub status: FeedStatus,
    pub rows: VecDeque<Row>,
    pub alerts: VecDeque<Row>,
    pub totals: Totals,
    pub poll: Poll,
    /// Kata yang disembunyikan dari panel dan overlay, huruf kecil.
    blocked: Vec<String>,
    /// Penonton yang disembunyikan dari panel dan overlay.
    hidden: Vec<Person>,
    gifters: HashMap<String, (Person, u64)>,
    /// Berubah setiap ada kejadian, untuk mengetahui perlu tidaknya menggambar ulang.
    pub seq: u64,
}

impl Default for Feed {
    fn default() -> Self {
        Self {
            status: FeedStatus::Off,
            rows: VecDeque::new(),
            alerts: VecDeque::new(),
            totals: Totals::default(),
            poll: Poll::default(),
            blocked: vec![],
            hidden: vec![],
            gifters: HashMap::new(),
            seq: 0,
        }
    }
}

const MAX_ROWS: usize = 400;
const MAX_ALERTS: usize = 50;

impl Feed {
    /// Mengosongkan data LIVE sebelumnya; daftar yang disembunyikan tetap.
    pub fn reset(&mut self) {
        let (blocked, hidden) = (std::mem::take(&mut self.blocked), std::mem::take(&mut self.hidden));
        *self = Self { blocked, hidden, seq: self.seq, ..Self::default() };
    }

    /// Menyamakan daftar yang disembunyikan dengan pengaturan. Penonton yang baru masuk daftar langsung hilang dari layar.
    pub fn hide(&mut self, words: &[String], people: &[Person]) {
        if self.blocked != words {
            self.blocked = words.to_vec();
        }
        if self.hidden != people {
            self.hidden = people.to_vec();
            let seen = |r: &Row| r.event.user().is_none_or(|u| !people.iter().any(|h| h.is(u)));
            self.rows.retain(seen);
            self.alerts.retain(seen);
            self.seq += 1;
        }
    }

    fn is_hidden(&self, p: &Person) -> bool {
        self.hidden.iter().any(|h| h.is(p))
    }

    /// Pemberi gift terbanyak, urut dari yang terbesar.
    pub fn ranking(&self, n: usize) -> Vec<(String, u64)> {
        let mut v: Vec<_> = self.gifters.values().filter(|(u, _)| !self.is_hidden(u)).map(|(u, d)| (u.name.clone(), *d)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }

    pub fn apply(&mut self, event: LiveEvent, at_ms: u64, test: bool) {
        let hidden = event.user().is_some_and(|u| self.is_hidden(u));
        if let LiveEvent::Chat { user, text } = &event {
            let low = text.to_lowercase();
            if self.blocked.iter().any(|w| !w.is_empty() && low.contains(w)) {
                return;
            }
            if !test && !hidden {
                self.poll.vote(user.key(), text);
            }
        }
        self.seq += 1;
        let row = Row { seq: self.seq, at_ms, event, test };
        if !test {
            self.count(&row.event);
        }
        // Hitungannya tetap masuk, karena koin dan sukanya memang diterima.
        if hidden {
            return;
        }
        match &row.event {
            LiveEvent::Viewers { .. } => return,
            LiveEvent::Gift { finished: true, .. } | LiveEvent::Follow { .. } | LiveEvent::Share { .. } => {
                self.alerts.push_back(row.clone());
                if self.alerts.len() > MAX_ALERTS {
                    self.alerts.pop_front();
                }
            }
            _ => {}
        }
        // Gift beruntun dan suka dari orang yang sama memperbarui barisnya, tidak menumpuk.
        if let Some(old) = self.rows.iter_mut().rev().take(30).find(|r| r.test == test && same_run(&r.event, &row.event)) {
            let added = match (&old.event, &row.event) {
                (LiveEvent::Like { count, .. }, LiveEvent::Like { user, count: more, total }) => {
                    LiveEvent::Like { user: user.clone(), count: count + more, total: *total }
                }
                _ => row.event,
            };
            old.event = added;
            old.at_ms = at_ms;
            return;
        }
        self.rows.push_back(row);
        if self.rows.len() > MAX_ROWS {
            self.rows.pop_front();
        }
    }

    fn count(&mut self, e: &LiveEvent) {
        let t = &mut self.totals;
        match e {
            LiveEvent::Viewers { now } => {
                t.viewers = *now;
                t.peak = t.peak.max(*now);
            }
            LiveEvent::Like { count, total, .. } => t.likes = total.unwrap_or(t.likes + *count as u64).max(t.likes),
            LiveEvent::Follow { .. } => t.follows += 1,
            LiveEvent::Gift { user, count, diamonds_each, finished: true, .. } => {
                let d = *count as u64 * *diamonds_each as u64;
                t.diamonds += d;
                let sum = self.gifters.entry(user.key().to_owned()).or_default();
                *sum = (user.clone(), sum.1 + d);
            }
            _ => {}
        }
    }
}

fn same_run(a: &LiveEvent, b: &LiveEvent) -> bool {
    match (a, b) {
        (LiveEvent::Gift { user: u1, streak: s1, finished: false, .. }, LiveEvent::Gift { user: u2, streak: s2, .. }) => {
            u1 == u2 && s1 == s2
        }
        (LiveEvent::Like { user: u1, .. }, LiveEvent::Like { user: u2, .. }) => u1 == u2,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gift(count: u32, finished: bool) -> LiveEvent {
        LiveEvent::Gift { user: "rani".into(), name: "Mawar".into(), count, diamonds_each: 1, streak: "9".into(), finished }
    }

    #[test]
    fn gift_streak_is_one_row_counted_once() {
        let mut f = Feed::default();
        f.apply(gift(1, false), 0, false);
        f.apply(gift(4, false), 1, false);
        f.apply(gift(5, true), 2, false);
        assert_eq!((f.rows.len(), f.totals.diamonds, f.alerts.len()), (1, 5, 1));
        assert_eq!(f.rows[0].event, gift(5, true));
        f.apply(gift(1, true), 3, false);
        assert_eq!(f.rows.len(), 2);
    }

    #[test]
    fn test_events_never_change_totals() {
        let mut f = Feed::default();
        f.apply(gift(100, true), 0, true);
        f.apply(LiveEvent::Follow { user: "a".into() }, 0, true);
        assert_eq!(f.totals, Totals::default());
        assert_eq!(f.alerts.len(), 2);
    }

    #[test]
    fn poll_takes_last_vote_per_person() {
        let mut f = Feed::default();
        let mut say = |u: &str, t: &str| f.apply(LiveEvent::Chat { user: u.into(), text: t.into() }, 0, false);
        say("a", "1");
        f.poll.start(2);
        let mut say = |u: &str, t: &str| f.apply(LiveEvent::Chat { user: u.into(), text: t.into() }, 0, false);
        for (u, t) in [("a", "1"), ("a", " 2 "), ("b", "2"), ("c", "3"), ("d", "halo")] {
            say(u, t);
        }
        assert_eq!(f.poll.counts(), [0, 2]);
    }

    #[test]
    fn blocked_words_and_ranking() {
        let mut f = Feed { blocked: vec!["spam".into()], ..Feed::default() };
        f.apply(LiveEvent::Chat { user: "a".into(), text: "Ini SPAM".into() }, 0, false);
        assert!(f.rows.is_empty());
        f.apply(gift(3, true), 0, false);
        assert_eq!(f.ranking(5), [("rani".to_owned(), 3)]);
        f.reset();
        assert!(f.ranking(5).is_empty() && f.blocked.len() == 1);
    }

    #[test]
    fn hidden_viewers_leave_the_screen_but_their_gifts_still_count() {
        let who = |name: &str, handle: &str| Person { name: name.into(), handle: handle.into() };
        let chat = |user| LiveEvent::Chat { user, text: "1".into() };
        let mut f = Feed::default();
        f.poll.start(2);
        for u in [who("Rani", "rani1"), who("Rani", "rani2")] {
            f.apply(chat(u.clone()), 0, false);
            f.apply(LiveEvent::Follow { user: u }, 0, false);
        }
        f.hide(&[], &[who("Nama Lama", "rani1")]);
        assert_eq!((f.rows.len(), f.alerts.len()), (2, 1), "akun bernama sama tidak ikut hilang");
        let gift = |user| LiveEvent::Gift { user, name: "Rose".into(), count: 5, diamonds_each: 1, streak: "1".into(), finished: true };
        f.apply(gift(who("Ganti Nama", "rani1")), 0, false);
        f.apply(chat(who("Ganti Nama", "rani1")), 0, false);
        assert_eq!((f.rows.len(), f.alerts.len(), f.totals.diamonds, f.poll.counts()), (2, 1, 5, vec![2, 0]));
        assert!(f.ranking(5).is_empty());
        f.reset();
        f.apply(chat(who("Rani", "rani1")), 0, false);
        assert!(f.rows.is_empty(), "tetap tersembunyi di LIVE berikutnya");
        f.hide(&[], &[]);
        f.apply(chat(who("Rani", "rani1")), 0, false);
        assert_eq!(f.rows.len(), 1);
    }

    #[test]
    fn rows_are_bounded_and_likes_merge() {
        let mut f = Feed::default();
        for i in 0..1000 {
            f.apply(LiveEvent::Chat { user: i.to_string().as_str().into(), text: "x".into() }, 0, false);
        }
        assert_eq!(f.rows.len(), MAX_ROWS);
        f.apply(LiveEvent::Like { user: "b".into(), count: 3, total: Some(10) }, 0, false);
        f.apply(LiveEvent::Like { user: "b".into(), count: 2, total: Some(12) }, 0, false);
        assert_eq!(f.totals.likes, 12);
        assert!(matches!(f.rows.back().map(|r| &r.event), Some(LiveEvent::Like { count: 5, .. })));
    }
}
