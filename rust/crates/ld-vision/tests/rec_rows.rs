//! Opt-in: reads labelled chat lines with the app's reader and prints how many come out exactly right, so the
//! Rust reader can be checked against the Python scorer on the same pixels. LD_ROWS holds list.tsv
//! (file, width, height, label already normalised) and the lines as raw BGR files; LD_SCRIPT is korean or cjk.
//! LD_ROWS=<dir> LD_SCRIPT=cjk cargo test --release -p ld-vision --test rec_rows -- --ignored --nocapture
use ld_vision::capture::Frame;
use ld_vision::ocr::get_rec;

fn norm(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| match c {
            '（' => '(',
            '）' => ')',
            '：' => ':',
            '！' => '!',
            '？' => '?',
            '，' => ',',
            '［' => '[',
            '］' => ']',
            'I' => 'l',
            c => c,
        })
        .collect();
    s.split_whitespace().collect()
}

#[test]
#[ignore]
fn read_labelled_rows() {
    let dir = std::path::PathBuf::from(std::env::var("LD_ROWS").expect("LD_ROWS"));
    let script = std::env::var("LD_SCRIPT").expect("LD_SCRIPT");
    let list = std::fs::read_to_string(dir.join("list.tsv")).unwrap();
    let mut frames = Vec::new();
    let mut labels = Vec::new();
    for line in list.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        frames.push(Frame {
            width: f[1].parse().unwrap(),
            height: f[2].parse().unwrap(),
            bgr: std::fs::read(dir.join(f[0])).unwrap(),
        });
        labels.push(norm(f[3]));
    }
    let rec = get_rec(&script, Some(2)).unwrap();
    let got = rec.lock().unwrap().recognize(&frames).unwrap();
    let exact = got.iter().zip(&labels).filter(|((t, _), l)| norm(t) == **l).count();
    println!("{script}: {exact} of {} lines exactly right ({:.1}%)", labels.len(), 100.0 * exact as f64 / labels.len() as f64);
}
