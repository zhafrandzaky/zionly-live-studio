//! Efek dinamis: membingkai ulang seluruh kanvas untuk menegaskan reaksi atau mengarahkan perhatian.
//!
//! Efek tidak mengubah letak sumber di proyek. Yang berubah hanya cara adegan jadi dibingkai, jadi pengguna tetap bisa
//! berhenti kapan saja dan susunannya utuh.
use std::time::{Duration, Instant};
use zionly_domain::model::{Id, Orientation, Pose};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    /// Memperbesar satu sumber sampai memenuhi kanvas, sampai dimatikan.
    Focus(Id),
    /// Menggelapkan semuanya selain satu sumber, sampai dimatikan.
    Spotlight(Id),
    /// Memperbesar sekejap ke satu sumber lalu kembali.
    Punch(Id),
    Shake,
}

const MOVE: f32 = 0.45;
const PUNCH: f32 = 1.3;
const SHAKE: f32 = 0.8;
const DIM: f32 = 0.7;

/// Bagian kanvas yang terlihat: titik tengah dalam satuan kanvas dan pembesarannya.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Framing {
    x: f32,
    y: f32,
    zoom: f32,
}

impl Framing {
    fn whole(o: Orientation) -> Self {
        let (w, h) = o.size();
        Self { x: w / 2.0, y: h / 2.0, zoom: 1.0 }
    }

    /// Membingkai `p` sebesar mungkin tanpa keluar dari kanvas.
    fn around(p: &Pose, o: Orientation, most: f32) -> Self {
        let (cw, ch) = o.size();
        let (s, c) = p.rot.to_radians().sin_cos();
        let (w, h) = (p.w * c.abs() + p.h * s.abs(), p.w * s.abs() + p.h * c.abs());
        let zoom = (cw / w.max(1.0)).min(ch / h.max(1.0)).clamp(1.0, most);
        let within = |v: f32, side: f32| v.clamp(side / zoom / 2.0, side - side / zoom / 2.0);
        Self { x: within(p.cx, cw), y: within(p.cy, ch), zoom }
    }

    fn toward(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self { x: mix(self.x, to.x), y: mix(self.y, to.y), zoom: mix(self.zoom, to.zoom) }
    }

    pub fn apply(&self, p: Pose, o: Orientation) -> Pose {
        let (cw, ch) = o.size();
        Pose {
            cx: cw / 2.0 + (p.cx - self.x) * self.zoom,
            cy: ch / 2.0 + (p.cy - self.y) * self.zoom,
            w: p.w * self.zoom,
            h: p.h * self.zoom,
            rot: p.rot,
        }
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sumber yang sedang ditahan oleh efek yang bisa dinyalakan dan dimatikan.
#[derive(Clone, Copy)]
struct Held {
    id: Option<Id>,
    since: Instant,
    until: Option<Instant>,
}

impl Held {
    fn new(now: Instant) -> Self {
        Self { id: None, since: now, until: None }
    }
    fn toggle(&mut self, id: Id, now: Instant, hold: Option<Duration>) {
        let id = (self.id != Some(id)).then_some(id);
        *self = Self { id, since: now, until: hold.filter(|_| id.is_some()).map(|h| now + h) };
    }
    fn release_when_due(&mut self, now: Instant) -> bool {
        let due = self.until.is_some_and(|u| now >= u);
        if due {
            *self = Self::new(now);
        }
        due
    }
}

/// Yang harus dilakukan pada kanvas saat ini.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shot {
    pub framing: Framing,
    /// Sumber yang sedang dituju.
    pub target: Option<Id>,
    /// Sumber yang tetap terang dan seberapa gelap sisanya.
    pub spotlight: Option<(Id, f32)>,
}

pub struct Director {
    focus: Held,
    light: Held,
    /// Sumber yang disorot sebelumnya, supaya gelapnya hilang perlahan.
    lit: Option<Id>,
    burst: Option<(Effect, Instant)>,
    /// Bingkai saat efek terakhir berganti, dan bingkai yang terakhir dipakai.
    from: [Framing; 2],
    last: [Framing; 2],
}

impl Default for Director {
    fn default() -> Self {
        let whole = [Framing::whole(Orientation::Portrait), Framing::whole(Orientation::Landscape)];
        // Sudah selesai sejak awal, supaya bingkai pertama langsung utuh.
        let held = Held::new(Instant::now());
        Self { focus: held, light: held, lit: None, burst: None, from: whole, last: whole }
    }
}

impl Director {
    /// `hold`: berapa lama fokus dan sorot bertahan. `None` berarti sampai ditekan lagi.
    pub fn play(&mut self, e: Effect, hold: Option<Duration>, now: Instant) {
        match e {
            Effect::Focus(id) => {
                self.from = self.last;
                self.focus.toggle(id, now, hold);
            }
            Effect::Spotlight(id) => {
                self.light.toggle(id, now, hold);
                self.lit = self.light.id.or(self.lit);
            }
            Effect::Punch(_) | Effect::Shake => self.burst = Some((e, now)),
        }
    }

    pub fn stop(&mut self, now: Instant) {
        if self.focus.id.is_some() {
            self.from = self.last;
            self.focus = Held::new(now);
        }
        if self.light.id.is_some() {
            self.light = Held::new(now);
        }
        self.burst = None;
    }

    /// Dibaca antarmuka untuk menandai tombol yang aktif.
    pub fn held(&self) -> (Option<Id>, Option<Id>) {
        (self.focus.id, self.light.id)
    }

    /// Bingkai untuk satu kanvas, atau `None` bila tidak ada efek. `pose` memberi letak sumber di adegan yang tampil.
    pub fn shot(&mut self, o: Orientation, now: Instant, pose: impl Fn(Id) -> Option<Pose>) -> Option<Shot> {
        if self.focus.release_when_due(now) {
            self.from = self.last;
        }
        self.light.release_when_due(now);
        let age = |t: Instant| now.saturating_duration_since(t).as_secs_f32();
        let whole = Framing::whole(o);

        let aim = self.focus.id.and_then(&pose).map_or(whole, |p| Framing::around(&p, o, 6.0));
        let mut framing = self.from[o.index()].toward(aim, ease(age(self.focus.since) / MOVE));
        self.last[o.index()] = framing;

        let shade = ease(age(self.light.since) / MOVE);
        let shade = if self.light.id.is_some() { shade } else { 1.0 - shade } * DIM;
        let spotlight = self.lit.filter(|id| shade > 0.0 && pose(*id).is_some()).map(|id| (id, shade));

        if let Some((e, t)) = self.burst {
            let t = age(t);
            match e {
                Effect::Punch(id) if t < PUNCH => {
                    let to = pose(id).map_or(Framing { zoom: 1.35, ..whole }, |p| Framing::around(&p, o, 1.35));
                    let k = ease(t / 0.14) * (1.0 - ease((t - PUNCH + 0.5) / 0.5));
                    framing = framing.toward(Framing { zoom: framing.zoom * to.zoom, ..to }, k);
                }
                Effect::Shake if t < SHAKE => {
                    let fade = 1.0 - t / SHAKE;
                    let side = o.size().0.min(o.size().1);
                    // Diperbesar sedikit supaya tepi kanvas tidak ikut terlihat saat bergoyang.
                    framing.zoom *= 1.0 + 0.07 * fade;
                    framing.x += side * 0.026 * fade * (t * 61.0).sin();
                    framing.y += side * 0.020 * fade * (t * 47.0 + 1.0).sin();
                }
                _ => self.burst = None,
            }
        }
        let target = match self.burst {
            Some((Effect::Punch(id), _)) => Some(id),
            _ => self.focus.id,
        };
        (framing != whole || spotlight.is_some()).then_some(Shot { framing, target, spotlight })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: Orientation = Orientation::Landscape;
    const CAMERA: Pose = Pose { cx: 1680.0, cy: 900.0, w: 480.0, h: 270.0, rot: 0.0 };

    fn whole_canvas(s: &Shot) -> [f32; 4] {
        let (w, h) = O.size();
        let p = s.framing.apply(Pose { cx: w / 2.0, cy: h / 2.0, w, h, rot: 0.0 }, O);
        [p.cx - p.w / 2.0, p.cy - p.h / 2.0, p.cx + p.w / 2.0, p.cy + p.h / 2.0]
    }

    fn covers(s: &Shot) -> bool {
        let e = whole_canvas(s);
        e[0] <= 0.5 && e[1] <= 0.5 && e[2] >= O.size().0 - 0.5 && e[3] >= O.size().1 - 0.5
    }

    #[test]
    fn focus_fills_the_canvas_then_returns() {
        let mut d = Director::default();
        let t0 = Instant::now() + Duration::from_secs(5);
        let at = |s: f32| t0 + Duration::from_secs_f32(s);
        let find = |_| Some(CAMERA);
        assert_eq!(d.shot(O, t0, find), None);
        d.play(Effect::Focus(1), None, t0);
        let half = d.shot(O, at(0.2), find).expect("bergerak");
        assert!(covers(&half));
        let full = d.shot(O, at(1.0), find).expect("penuh").framing.apply(CAMERA, O);
        assert!((full.w - 1920.0).abs() < 1.0 && (full.cx - 960.0).abs() < 1.0, "{full:?}");
        d.play(Effect::Focus(1), None, at(2.0));
        // Kembali perlahan dari keadaan terakhir, tanpa melompat.
        let back = d.shot(O, at(2.0), find).expect("mulai kembali").framing.apply(CAMERA, O);
        assert!((back.w - full.w).abs() < 1.0);
        assert_eq!(d.shot(O, at(3.0), find), None);
    }

    #[test]
    fn hold_ends_by_itself_and_bursts_never_show_the_edge() {
        let mut d = Director::default();
        let t0 = Instant::now() + Duration::from_secs(5);
        let find = |_| Some(CAMERA);
        d.play(Effect::Spotlight(1), Some(Duration::from_secs(2)), t0);
        assert_eq!(d.shot(O, t0 + Duration::from_secs(1), find).and_then(|s| s.spotlight), Some((1, DIM)));
        d.shot(O, t0 + Duration::from_secs(2), find);
        assert_eq!(d.shot(O, t0 + Duration::from_secs(3), find), None);
        for e in [Effect::Shake, Effect::Punch(1), Effect::Punch(9)] {
            let start = t0 + Duration::from_secs(10);
            d.play(e, None, start);
            for ms in (0..1500).step_by(10) {
                let pose = |id| (id == 1).then_some(CAMERA);
                if let Some(s) = d.shot(O, start + Duration::from_millis(ms), pose) {
                    assert!(covers(&s), "{e:?} {ms} ms: {:?}", whole_canvas(&s));
                }
            }
            assert_eq!(d.shot(O, start + Duration::from_secs(2), find), None);
        }
    }
}
