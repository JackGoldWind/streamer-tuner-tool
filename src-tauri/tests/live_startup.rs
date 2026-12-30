//! Tiempos de arranque en la máquina real: `cargo test --test live_startup -- --ignored --nocapture`.
use std::time::Instant;
use streamer_tuner_lib::{procs::SysLookup, sampler, sources, store};

#[test]
#[ignore]
fn startup_times() {
    let mut t = Instant::now();
    let mut lap = |n: &str| {
        println!("{n}: {:?}", t.elapsed());
        t = Instant::now();
    };
    let pdh = sources::pdh::PdhSource::new();
    lap("pdh");
    let nvml = sources::nvml::NvmlSource::new();
    lap("nvml");
    let rtss = sources::rtss::RtssSource::new();
    lap("rtss");
    let vr = sources::steamvr::SteamVrSource::new();
    lap("steamvr");
    let lookup = SysLookup::new();
    lap("lookup");
    drop((pdh, nvml, rtss, vr, lookup));
    lap("drop");
    let mut s = sampler::Sources::real(&store::ObsSettings::default());
    lap("real");
    for i in 0..3 {
        sampler::take_snapshot(&mut s, i);
        lap("snapshot");
        std::thread::sleep(std::time::Duration::from_millis(500));
        lap("(espera)");
    }
}
