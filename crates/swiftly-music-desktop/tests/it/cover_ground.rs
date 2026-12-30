//! The ground made from a cover.

use swiftly_music_desktop::cover_ground::{Cover, HEIGHT, WIDTH, bake};

fn plain(side: usize, rgb: [u8; 3]) -> Vec<u8> {
    (0..side * side)
        .flat_map(|_| [rgb[0], rgb[1], rgb[2], 255])
        .collect()
}

#[test]
fn a_ground_has_its_size_and_no_holes() {
    let red = plain(100, [200, 30, 30]);
    let cover = Cover {
        rgba: &red,
        width: 100,
        height: 100,
    };
    let ground = bake(&[cover]).unwrap_or_default();
    assert_eq!(ground.len(), WIDTH * HEIGHT * 4);
    assert!(ground.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    // It keeps the cover's hue.
    let middle = &ground[(HEIGHT / 2 * WIDTH + WIDTH / 2) * 4..][..3];
    assert!(middle[0] > middle[1] && middle[0] > middle[2], "{middle:?}");
}

#[test]
fn white_text_stays_readable_on_a_white_cover() {
    let white = plain(64, [255, 255, 255]);
    let cover = Cover {
        rgba: &white,
        width: 64,
        height: 64,
    };
    for ground in [bake(&[cover]), bake(&[cover; 4])] {
        let brightest = ground.unwrap_or_default().into_iter().enumerate();
        let brightest = brightest.filter(|(i, _)| i % 4 != 3).map(|(_, v)| v).max();
        assert!(brightest.is_some_and(|v| v > 0 && v < 130), "{brightest:?}");
    }
}

#[test]
fn what_is_no_cover_gives_no_ground() {
    let small = plain(4, [1, 2, 3]);
    let cover = Cover {
        rgba: &small,
        width: 4,
        height: 4,
    };
    assert!(bake(&[]).is_none());
    assert!(bake(&[cover, cover]).is_none());
    // Fewer bytes than the size says.
    let short = Cover { width: 9, ..cover };
    assert!(bake(&[short]).is_none());
}
