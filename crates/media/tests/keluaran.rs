//! Uji menyeluruh: gambar dan suara dari mesin sampai menjadi berkas dan siaran RTMP sungguhan.
#![allow(clippy::unwrap_used)]
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zionly_domain::model::{Item, Kind, Orientation, Project};
use zionly_media::engine::Engine;
use zionly_media::ffmpeg::Codec;
use zionly_media::output::{Config, Output, State, Target};
use zionly_media::replay::Replay;
use zionly_media::{audio, ffmpeg};

fn project() -> Project {
    let mut p = Project::default();
    p.audio.clear();
    let kind = Kind::Color { a: [255, 0, 0, 255], b: [255, 0, 0, 255], angle: 0.0 };
    let mut red = Item::new(100, "merah".into(), kind);
    red.sync_size((540, 960), Orientation::Portrait);
    red.fit(Orientation::Portrait, true);
    p.scenes[0].items.push(red);
    // Jam bergerak memastikan mesin terus menggambar.
    p.scenes[0].items.push(Item::new(101, "jam".into(), Kind::Clock { seconds: true, style: Default::default() }));
    p.settings.short_side = 720;
    p
}

fn config(p: &Project, orientation: Orientation) -> Config {
    let (w, h) = p.canvas_px(orientation);
    Config { w, h, orientation, fps: 30, video_kbps: 1500, audio_kbps: 128, encoder: String::new(), codec: Default::default() }
}

fn wait(o: &Output, secs: u64, ok: impl Fn(&State) -> bool) -> State {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let s = o.stats.lock().state.clone();
        if ok(&s) || Instant::now() > end {
            return s;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn probe(f: &Path, stream: &str, fields: &str) -> Vec<String> {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", stream, "-show_entries", &format!("stream={fields}"), "-of", "default=nk=1:nw=1"])
        .arg(f)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect()
}

fn mean_volume(f: &Path) -> f32 {
    let o = Command::new("ffmpeg").args(["-hide_banner", "-i"]).arg(f).args(["-af", "volumedetect", "-f", "null", "-"]).output().unwrap();
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    e.split_once("mean_volume: ").unwrap().1.split_whitespace().next().unwrap().parse().unwrap()
}

/// Warna piksel di pojok kiri atas pada detik pertama.
fn corner(f: &Path) -> Vec<u8> {
    Command::new("ffmpeg")
        .args(["-v", "error", "-ss", "1", "-i"])
        .arg(f)
        .args(["-frames:v", "1", "-vf", "crop=2:2:20:20,scale=1:1,format=rgb24", "-f", "rawvideo", "-"])
        .output()
        .unwrap()
        .stdout
}

/// Lebih panjang dari tes mana pun, supaya nada tidak habis lebih dulu saat FFmpeg lambat menyala.
fn tone() -> std::sync::Arc<Vec<[f32; 2]>> {
    std::sync::Arc::new((0..48000 * 60).map(|i| [(i as f32 * 440.0 * std::f32::consts::TAU / 48000.0).sin() * 0.3; 2]).collect())
}

#[test]
fn records_both_orientations_in_sync() {
    assert!(ffmpeg::locate("").is_some(), "uji ini butuh ffmpeg");
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::start(project());
    e.mixer.play(tone(), 1.0);
    let p = e.project.lock().clone();
    let outs: Vec<(Orientation, PathBuf, Output)> = [Orientation::Portrait, Orientation::Landscape]
        .into_iter()
        .map(|o| {
            let path = dir.path().join(format!("{o:?}.mp4"));
            (o, path.clone(), Output::start(Target::File(path), config(&p, o), e.sinks.clone(), e.mixer.clone()))
        })
        .collect();
    for (_, _, o) in &outs {
        assert_eq!(wait(o, 15, |s| *s == State::Running), State::Running);
    }
    std::thread::sleep(Duration::from_secs(4));
    for (orient, path, o) in &outs {
        o.stop();
        assert_eq!(wait(o, 20, |s| matches!(s, State::Ended | State::Failed(_))), State::Ended);
        let (w, h) = p.canvas_px(*orient);
        assert_eq!(
            probe(path, "v", "codec_name,width,height,r_frame_rate"),
            ["h264".to_owned(), w.to_string(), h.to_string(), "30/1".into()]
        );
        let secs = |s| probe(path, s, "duration")[0].parse::<f32>().unwrap();
        let (v, a) = (secs("v"), secs("a"));
        assert!(v > 3.5 && (v - a).abs() < 0.15, "video {v} audio {a}");
        assert!((-20.0..-8.0).contains(&mean_volume(path)), "{}", mean_volume(path));
        assert!(!path.with_extension("rekam.mp4").exists());
    }
    let c = corner(&outs[0].1);
    assert!(c[0] > 235 && c[1] < 25 && c[2] < 25, "{c:?}");
    e.shutdown();
}

#[test]
fn replay_keeps_only_the_last_seconds() {
    assert!(ffmpeg::locate("").is_some(), "uji ini butuh ffmpeg");
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::start(project());
    e.mixer.play(tone(), 1.0);
    let p = e.project.lock().clone();
    let r = Replay::start(config(&p, Orientation::Portrait), 4, e.sinks.clone(), e.mixer.clone()).unwrap();
    // Dihitung sejak potongan pertama jadi. Di mesin yang sibuk, menyalakan FFmpeg saja bisa beberapa detik.
    let end = Instant::now() + Duration::from_secs(20);
    while let Err(e) = r.saver()(&dir.path().join("pertama.mp4")) {
        assert!(Instant::now() < end, "{e:#}");
    }
    std::thread::sleep(Duration::from_secs(8));
    let f = dir.path().join("ulang.mp4");
    r.saver()(&f).unwrap();
    let secs = |s| probe(&f, s, "duration")[0].parse::<f32>().unwrap();
    let (v, a) = (secs("v"), secs("a"));
    assert!((3.5..4.6).contains(&v) && (v - a).abs() < 0.2, "video {v} audio {a}");
    let c = corner(&f);
    assert!(c[0] > 235 && c[1] < 25 && c[2] < 25, "{c:?}");
    e.shutdown();
}

#[test]
fn records_hevc_where_the_encoder_exists() {
    assert!(ffmpeg::locate("").is_some(), "uji ini butuh ffmpeg");
    ffmpeg::detect_encoders();
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::start(project());
    let p = e.project.lock().clone();
    let path = dir.path().join("hevc.mp4");
    let cfg = Config { codec: Codec::Hevc, ..config(&p, Orientation::Portrait) };
    let o = Output::start(Target::File(path.clone()), cfg, e.sinks.clone(), e.mixer.clone());
    if ffmpeg::encoders(Codec::Hevc).unwrap().is_empty() {
        let s = wait(&o, 15, |s| matches!(s, State::Failed(_)));
        assert!(matches!(&s, State::Failed(m) if m.contains("HEVC")), "{s:?}");
    } else {
        assert_eq!(wait(&o, 20, |s| *s == State::Running), State::Running);
        std::thread::sleep(Duration::from_secs(2));
        o.stop();
        assert_eq!(wait(&o, 20, |s| matches!(s, State::Ended | State::Failed(_))), State::Ended);
        assert_eq!(probe(&path, "v", "codec_name,codec_tag_string,color_space"), ["hevc", "hvc1", "bt709"]);
        let c = corner(&path);
        assert!(c[0] > 230 && c[1] < 28 && c[2] < 28, "{c:?}");
    }
    e.shutdown();
}

#[test]
fn streams_to_a_real_rtmp_server_and_reconnects() {
    assert!(ffmpeg::locate("").is_some(), "uji ini butuh ffmpeg");
    let dir = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let url = format!("rtmp://127.0.0.1:{port}/live/kunci");
    let server = |name: &str| {
        let f = dir.path().join(name);
        let c = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "flv", "-listen", "1", "-i", &url, "-c", "copy"])
            .arg(&f)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        (f, c)
    };
    let (_, mut first) = server("satu.mkv");
    std::thread::sleep(Duration::from_millis(700));
    let e = Engine::start(project());
    let p = e.project.lock().clone();
    let target = Target::Rtmp { server: format!("rtmp://127.0.0.1:{port}/live"), key: "kunci".into() };
    let o = Output::start(target, config(&p, Orientation::Portrait), e.sinks.clone(), e.mixer.clone());
    assert_eq!(wait(&o, 15, |s| *s == State::Running), State::Running);
    std::thread::sleep(Duration::from_secs(2));
    first.kill().unwrap();
    first.wait().unwrap();
    let s = wait(&o, 15, |s| matches!(s, State::Reconnecting { .. }));
    assert!(matches!(s, State::Reconnecting { .. }), "{s:?}");
    let (f2, mut second) = server("dua.mkv");
    assert_eq!(wait(&o, 25, |s| *s == State::Running), State::Running);
    std::thread::sleep(Duration::from_secs(4));
    o.stop();
    assert_eq!(wait(&o, 15, |s| matches!(s, State::Ended | State::Failed(_))), State::Ended);
    let _ = second.wait();
    assert_eq!(probe(&f2, "v", "codec_name,width,height"), ["h264", "720", "1280"]);
    assert_eq!(probe(&f2, "a", "codec_name"), ["aac"]);
    e.shutdown();
}

#[test]
fn unreachable_server_fails_clearly() {
    assert!(ffmpeg::locate("").is_some(), "uji ini butuh ffmpeg");
    let e = Engine::start(project());
    let p = e.project.lock().clone();
    let target = Target::Rtmp { server: "rtmp://127.0.0.1:1/live".into(), key: "RAHASIA".into() };
    let o = Output::start(target, config(&p, Orientation::Portrait), e.sinks.clone(), e.mixer.clone());
    let State::Failed(m) = wait(&o, 15, |s| matches!(s, State::Failed(_))) else { panic!("harus gagal") };
    assert!(m.contains("Server tidak bisa dihubungi") && !m.contains("RAHASIA"), "{m}");
    e.shutdown();
}

#[test]
fn sound_files_and_videos_load() {
    assert!(ffmpeg::locate("").is_some(), "uji ini butuh ffmpeg");
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("v.mp4");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x240:d=2", "-f", "lavfi", "-i", "sine=d=2", "-shortest"])
        .arg(&f)
        .status()
        .unwrap();
    assert!(ok.success());
    let n = audio::load_sound(&f).unwrap().len();
    assert!((90_000..100_000).contains(&n), "{n}");
    let mut p = project();
    p.scenes[0].items.insert(1, Item::new(200, "video".into(), Kind::Video { path: f, looped: true }));
    let e = Engine::start(p);
    let end = Instant::now() + Duration::from_secs(10);
    let (mut picture, mut sound) = (false, false);
    while Instant::now() < end && !(picture && sound) {
        picture = e.project.lock().scenes[0].items[1].seen == Some((320.0, 240.0));
        sound = e.mixer.levels.lock().get(&200).is_some_and(|l| *l > 0.01);
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(picture && sound, "gambar {picture} suara {sound}");
    e.shutdown();
}
