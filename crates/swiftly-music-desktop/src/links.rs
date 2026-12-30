//! The addresses the app opens outside.

pub use swiftly_desktop::effects::DISCORD_URL as DISCORD;

/// "Auf GitHub melden": the form for a report, with the version and the system already in it.
pub fn report() -> String {
    swiftly_desktop::effects::error_report_url(
        crate::VERSION_ROW,
        swiftly_desktop::effects::platform_name(),
    )
}
