//! The short words and figures of the settings (`MusicSettingsWords` of the Apple app).

use swiftly_l10n::{Arg, t_args, tr};
use swiftly_queue::equalizer::EqPreset;
use swiftly_support::LookGlow;

/// "Original" for 0, else "320 kbit/s".
pub fn quality(kbps: u32) -> String {
    if kbps == 0 {
        tr("Original").to_owned()
    } else {
        t_args("%@ kbit/s", &[Arg::Str(kbps.to_string())])
    }
}

/// How long two songs overlap: "Aus" or "5 s".
pub fn fade(seconds: u32) -> String {
    if seconds == 0 {
        tr("Aus").to_owned()
    } else {
        t_args("%lld s", &[Arg::Int(i64::from(seconds))])
    }
}

/// The name of an equalizer preset.
pub fn preset(preset: EqPreset) -> &'static str {
    match preset {
        EqPreset::Off => tr("Aus"),
        EqPreset::Bass => tr("Bass"),
        EqPreset::Treble => tr("Höhen"),
        EqPreset::Vocal => tr("Stimme"),
        EqPreset::Acoustic => tr("Akustisch"),
        EqPreset::Electronic => tr("Elektronisch"),
        EqPreset::Headphones => tr("Kopfhörer"),
        EqPreset::Custom => tr("Eigene"),
    }
}

/// The light behind the pages.
pub fn glow(glow: LookGlow) -> &'static str {
    match glow {
        LookGlow::None => tr("Aus"),
        LookGlow::Off => tr("Dynamisch"),
        LookGlow::Soft | LookGlow::Bright => tr("Farbe"),
    }
}

/// "+3", "−3" with a real minus sign, "0".
pub fn signed(db: i32) -> String {
    match db {
        0 => "0".to_owned(),
        db if db > 0 => format!("+{db}"),
        db => format!("\u{2212}{}", db.unsigned_abs()),
    }
}

/// A band under its slider: "31", "125", "1k", "16k".
pub fn short_frequency(hertz: f32) -> String {
    if hertz >= 1000.0 {
        format!("{}k", (hertz / 1000.0) as u32)
    } else {
        format!("{}", hertz as u32)
    }
}

/// A band for a screen reader: "31 Hz", "1 kHz".
pub fn spoken_frequency(hertz: f32) -> String {
    if hertz >= 1000.0 {
        format!("{} kHz", (hertz / 1000.0) as u32)
    } else {
        format!("{} Hz", hertz as u32)
    }
}

/// "1,9 GB".
pub fn size(bytes: u64) -> String {
    let locale = swiftly_l10n::current_locale();
    swiftly_downloads::DownloadRules::size(
        i64::try_from(bytes).unwrap_or(i64::MAX),
        swiftly_vm::decimal_separator(locale.language()),
    )
}
