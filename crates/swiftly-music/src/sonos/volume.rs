//! Volume of one speaker and of a group (`Sonosmodell`): 0 to 100, one key press or one tap on
//! plus and minus is one step of 4.

/// One step of louder or quieter, for a key and for a tap on plus and minus.
pub const STEP: i32 = 4;

/// The range Sonos knows.
pub fn clamp(value: i32) -> i32 {
    value.clamp(0, 100)
}

/// One step up (`+1`) or down (`-1`) from `current`, kept inside 0 to 100.
pub fn stepped(current: i32, direction: i32) -> i32 {
    clamp(current.saturating_add(direction.signum().saturating_mul(STEP)))
}

/// The volume of a group: the mean of its members, `None` while none is known.
pub fn group_average(values: &[i32]) -> Option<i32> {
    if values.is_empty() {
        return None;
    }
    let sum: i64 = values.iter().map(|v| i64::from(*v)).sum();
    Some((sum / values.len() as i64) as i32)
}

/// **The single volumes as they will roughly be** after the group volume was set to `wanted`,
/// shown at once until the next poll brings the real values: each one in the ratio of the group
/// (`old_average` to `wanted`). Without a known average each one gets `wanted`.
pub fn scaled(values: &[i32], old_average: i32, wanted: i32) -> Vec<i32> {
    let wanted = clamp(wanted);
    values
        .iter()
        .map(|v| {
            if old_average > 0 {
                clamp((i64::from(*v) * i64::from(wanted) / i64::from(old_average)) as i32)
            } else {
                wanted
            }
        })
        .collect()
}
