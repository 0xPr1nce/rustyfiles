//! Disk tasima araci: rustyfiles kopyalama motoruyla (fastcopy) tam dogrulamali, gunluklu KOPYA.
//! Kaynaklara hic dokunmaz (tasima degil, kopya). Hicbir dosyanin uzerine yazmaz: cakisma = atla + raporla.
//!
//!   diskmove copy <liste.tsv>   her satir: KAYNAK<TAB>HEDEF_KLASOR (kaynak, hedef klasorun icine kopyalanir)
//!   diskmove resume             yarim kalan gunlukleri ayni kararlarla surdurur
//!
//! DISKMOVE_JOURNAL ortam degiskeni: gunluk klasoru (kalici bir yer olmali). Zorunlu.
//! Dogrulama: Verify::Full (her kopya diskten geri okunup bayt bayt karsilastirilir).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rf_win::fastcopy::{self, Resolve, Verify};
use rf_win::fileops::{NoRoom, Tracker, Transfer};

fn tracker() -> Arc<Tracker> {
    let mut t = Tracker::new(Box::new(|_, _, _| {}), Arc::new(AtomicBool::new(false)));
    t.ask = Some(Box::new(|cs: &[fastcopy::Conflict]| {
        for c in cs {
            println!("CAKISMA-ATLANDI\t{}\t{}", c.src.display(), c.dst.display());
        }
        Some(vec![Resolve::Skip; cs.len()])
    }));
    t.no_room = Some(Box::new(|d, need, free| {
        println!("YER-YOK\t{}\tgereken {} MB\tbos {} MB", d.display(), need >> 20, free >> 20);
        NoRoom::Cancel
    }));
    t.set_verify(Verify::Full);
    Arc::new(t)
}

fn watch(t: &Arc<Tracker>, label: String) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let (s, t) = (stop.clone(), t.clone());
    std::thread::spawn(move || {
        let start = Instant::now();
        while !s.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(15));
            let (d, tot) = t.bytes.get();
            if tot > 0 && !s.load(Ordering::Relaxed) {
                let secs = start.elapsed().as_secs_f64().max(1.0);
                println!("  ilerleme {label}: {:.1}/{:.1} GB  {:.0} MB/s", d as f64 / 1e9, tot as f64 / 1e9, d as f64 / 1e6 / secs);
            }
        }
    });
    stop
}

fn report(t: &Tracker) {
    for (hr, p) in t.failures.lock().unwrap().iter() {
        println!("BASARISIZ\t{hr:?}\t{}", p.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
    }
}

fn main() {
    let Some(jd) = std::env::var_os("DISKMOVE_JOURNAL") else {
        eprintln!("DISKMOVE_JOURNAL ayarlanmali");
        std::process::exit(2);
    };
    std::fs::create_dir_all(&jd).expect("gunluk klasoru");
    fastcopy::set_journal_dir(PathBuf::from(jd));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut bad = 0;
    match args.first().map(String::as_str) {
        Some("copy") => {
            let list = std::fs::read_to_string(&args[1]).expect("liste okunamadi");
            let list = list.trim_start_matches('\u{feff}');
            let mut groups: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
            for line in list.lines().filter(|l| !l.trim().is_empty()) {
                let (src, dst) = line.split_once('\t').expect("satir: KAYNAK<TAB>HEDEF");
                groups.entry(PathBuf::from(dst)).or_default().push(PathBuf::from(src));
            }
            let n = groups.len();
            for (i, (dst, srcs)) in groups.into_iter().enumerate() {
                std::fs::create_dir_all(&dst).expect("hedef klasor");
                println!("[{}/{n}] {} kaynak -> {}", i + 1, srcs.len(), dst.display());
                let t = tracker();
                let stop = watch(&t, format!("{}/{n}", i + 1));
                let r = fastcopy::transfer(Transfer::Copy, &srcs, &dst, t.clone());
                stop.store(true, Ordering::Relaxed);
                report(&t);
                match r {
                    Ok(true) => println!("TAMAM\t{}", dst.display()),
                    Ok(false) => { bad += 1; println!("EKSIK\t{}", dst.display()) }
                    Err(e) => { bad += 1; println!("HATA\t{}\t{e:#}", dst.display()) }
                }
            }
        }
        Some("resume") => {
            for j in fastcopy::interrupted() {
                println!("SURDURULUYOR {} ({}/{} dosya bitmis) -> {}", j.journal.display(), j.done, j.files, j.dest.display());
                let t = tracker();
                let stop = watch(&t, "resume".into());
                let r = fastcopy::resume(&j.journal, t.clone());
                stop.store(true, Ordering::Relaxed);
                report(&t);
                match r {
                    Ok(true) => println!("TAMAM\t{}", j.dest.display()),
                    Ok(false) => { bad += 1; println!("EKSIK\t{}", j.dest.display()) }
                    Err(e) => { bad += 1; println!("HATA\t{}\t{e:#}", j.dest.display()) }
                }
            }
        }
        _ => {
            eprintln!("kullanim: diskmove copy <liste.tsv> | diskmove resume");
            std::process::exit(2);
        }
    }
    println!("BITTI, sorunlu grup: {bad}");
    std::process::exit(if bad == 0 { 0 } else { 1 });
}
