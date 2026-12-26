use crate::Dir;
use arcx_av::{beats, peaks, scenes, silences};

fn near(got: f64, want: f64, slack: f64) -> bool { (got - want).abs() <= slack }

#[test]
fn click_tracks_at_several_tempos() {
    let dir = Dir::new("clicks");
    for bpm in [60.0, 72.0, 90.0, 104.0, 120.0, 128.0, 150.0, 174.0] {
        let gap = 60.0 / bpm;
        let file = dir.make("c.wav", &format!("-f lavfi -i aevalsrc='if(gte(t,0.3),0.7*sin(2*PI*1500*t)*exp(-60*mod(t-0.3,{gap})),0)':s=44100:d=14"));
        let b = beats(&file).unwrap();
        assert!(near(b.bpm, bpm, bpm * 0.005), "{bpm} was heard as {}", b.bpm);
        assert!(b.beats.len() as f64 >= 13.0 / gap - 2.0, "{} beats at {bpm}", b.beats.len());
        for t in &b.beats {
            let off = (t - 0.3 + gap / 2.0).rem_euclid(gap) - gap / 2.0;
            assert!(off.abs() < 0.012, "{bpm}: the beat at {t} is off by {off}");
        }
    }
}

/// Kick on 1 and 3, snare on 2 and 4, a hi-hat on every half beat, a held
/// chord, and noise: busier than clicks, and with sounds between the beats.
#[test]
fn a_drum_pattern_with_chords() {
    let dir = Dir::new("drums");
    for bpm in [85.0, 100.0, 124.0] {
        let g = 60.0 / bpm;
        let graph = format!("0.8*sin(2*PI*55*t)*exp(-18*mod(t,{0}))+0.4*(random(0)*2-1)*exp(-25*mod(t+{g},{0}))+0.12*(random(1)*2-1)*exp(-70*mod(t,{1}))+0.08*sin(2*PI*220*t)+0.08*sin(2*PI*277*t)", 2.0 * g, g / 2.0);
        let file = dir.make("d.mp3", &format!("-f lavfi -i aevalsrc='{graph}':s=44100:d=16"));
        let b = beats(&file).unwrap();
        assert!(near(b.bpm, bpm, 0.8), "{bpm} was heard as {}", b.bpm);
        let on = b.beats.iter().filter(|t| ((*t + g / 2.0).rem_euclid(g) - g / 2.0).abs() < 0.03).count();
        assert!(on * 10 >= b.beats.len() * 9, "{on} of {} on the beat", b.beats.len());
    }
}

#[test]
fn no_beat_where_there_is_none() {
    let dir = Dir::new("nobeat");
    for graph in ["anullsrc=d=8", "sine=300:d=8", "anoisesrc=d=8:a=0.3"] {
        let b = beats(&dir.make("n.wav", &format!("-f lavfi -i {graph}"))).unwrap();
        assert_eq!((b.bpm, b.beats.len()), (0.0, 0), "{graph}");
    }
    let film = dir.make("mute.mp4", "-f lavfi -i color=red:s=64x64:d=0.2 -pix_fmt yuv420p");
    assert!(beats(&film).unwrap_err().contains("no sound"));
    assert!(peaks(&film, 50).unwrap().is_empty());
}

#[test]
fn pauses() {
    let dir = Dir::new("pauses");
    // Sound at 0.5-1.2 and 2.0-2.9, over a hiss at -60 dB; a 0.1 s gap at 2.4.
    let file = dir.make("p.m4a", "-f lavfi -i aevalsrc='0.001*(random(0)*2-1)+0.3*sin(2*PI*300*t)*(between(t,0.5,1.2)+between(t,2,2.4)+between(t,2.5,2.9))|0':s=48000:d=4");
    let got = silences(&file, -40.0, 0.3).unwrap();
    let want = [(0.0, 0.5), (1.2, 2.0), (2.9, 4.0)];
    assert_eq!(got.len(), 3, "{got:?}");
    for (g, w) in got.iter().zip(want) { assert!(near(g.0, w.0, 0.03) && near(g.1, w.1, 0.03), "{got:?}"); }
    assert_eq!(silences(&file, -40.0, 0.05).unwrap().len(), 4);
    assert!(silences(&file, -80.0, 0.3).unwrap().is_empty(), "the hiss is louder than -80 dB");
}

#[test]
fn waveform() {
    let dir = Dir::new("peaks");
    let file = dir.make("w.wav", "-f lavfi -i aevalsrc='sin(2*PI*1000*t)*floor(t*4)/4':s=44100:d=1.01");
    let got = peaks(&file, 20).unwrap();
    assert_eq!(got.len(), 21);
    for (i, p) in got.iter().take(20).enumerate() {
        // Resampling rings a little next to each step.
        if i % 5 == 0 || i % 5 == 4 { continue; }
        assert!((*p as i32 - (i / 5 * 64).min(255) as i32).abs() <= 3, "{i}: {got:?}");
    }
}

#[test]
fn cuts_but_not_motion_or_flashes() {
    let dir = Dir::new("scenes");
    let file = dir.make("s.mp4", "-f lavfi -i testsrc=s=128x72:r=25:d=1 -f lavfi -i mandelbrot=s=128x72:r=25 \
        -f lavfi -i color=0x204060:s=128x72:r=25:d=1.2,drawbox=x='mod(t*225,128)':w=30:h=72:c=white:t=fill \
        -filter_complex [1]trim=duration=0.8,setpts=PTS-STARTPTS[m];[0][m][2]concat=n=3,drawbox=c=white:t=fill:enable='eq(n,60)' -pix_fmt yuv420p");
    assert_eq!(scenes(&file, 0.5).unwrap(), [1.0, 1.8]);
    // Two similar greys: found only when asked to be sensitive.
    let soft = dir.make("soft.mp4", "-f lavfi -i color=0x606060:s=64x64:r=25:d=0.6[a];color=0x6e6e6e:s=64x64:r=25:d=0.6[b];[a][b]concat -pix_fmt yuv420p");
    assert_eq!(scenes(&soft, 1.0).unwrap(), [0.6]);
    assert!(scenes(&soft, 0.3).unwrap().is_empty());
}
