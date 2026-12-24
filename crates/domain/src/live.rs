//! Kejadian selama LIVE dan ringkasannya, terlepas dari cara kejadian itu didapat.
use std::collections::{HashMap, VecDeque};

#[derive(Clone, PartialEq, Debug)]
pub enum LiveEvent {
    Chat {
        user: String,
        text: String,
    },
    /// `streak` menandai rangkaian gift yang sama. `finished` = jumlahnya sudah final.
    Gift {
        user: String,
        name: String,
        count: u32,
        diamonds_each: u32,
        streak: String,
        finished: bool,
    },
    Follow {
        user: String,
    },
    Share {
        user: String,
    },
    Like {
        user: String,
        count: u32,
        total: Option<u64>,
    },
    Join {
        user: String,
    },
    Viewers {
        now: u32,
    },
    Ended,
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
    pub blocked: Vec<String>,
    gifters: HashMap<String, u64>,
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
            gifters: HashMap::new(),
            seq: 0,
        }
    }
}

const MAX_ROWS: usize = 400;
const MAX_ALERTS: usize = 50;

impl Feed {
    /// Mengosongkan data LIVE sebelumnya; daftar kata tetap.
    pub fn reset(&mut self) {
        *self = Self { blocked: std::mem::take(&mut self.blocked), seq: self.seq, ..Self::default() };
    }

    /// Pemberi gift terbanyak, urut dari yang terbesar.
    pub fn ranking(&self, n: usize) -> Vec<(String, u64)> {
        let mut v: Vec<_> = self.gifters.iter().map(|(u, d)| (u.clone(), *d)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }

    pub fn apply(&mut self, event: LiveEvent, at_ms: u64, test: bool) {
        if let LiveEvent::Chat { user, text } = &event {
            let low = text.to_lowercase();
            if self.blocked.iter().any(|w| !w.is_empty() && low.contains(w)) {
                return;
            }
            if !test {
                self.poll.vote(user, text);
            }
        }
        self.seq += 1;
        let row = Row { seq: self.seq, at_ms, event, test };
        if !test {
            self.count(&row.event);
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
                *self.gifters.entry(user.clone()).or_default() += d;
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
    fn rows_are_bounded_and_likes_merge() {
        let mut f = Feed::default();
        for i in 0..1000 {
            f.apply(LiveEvent::Chat { user: i.to_string(), text: "x".into() }, 0, false);
        }
        assert_eq!(f.rows.len(), MAX_ROWS);
        f.apply(LiveEvent::Like { user: "b".into(), count: 3, total: Some(10) }, 0, false);
        f.apply(LiveEvent::Like { user: "b".into(), count: 2, total: Some(12) }, 0, false);
        assert_eq!(f.totals.likes, 12);
        assert!(matches!(f.rows.back().map(|r| &r.event), Some(LiveEvent::Like { count: 5, .. })));
    }
}
