use gtk::cairo::{Context, Error, FontSlant, FontWeight, Format, ImageSurface, LineJoin};
use std::f64::consts::{PI, TAU};

fn label(c: &Context, s: &str, x: f64, y: f64, w: f64, h: f64) -> Result<(), Error> {
    c.save()?;
    let e = c.text_extents(s)?;
    c.translate(x, y);
    c.scale(w / e.width(), h / e.height());
    c.move_to(-e.x_bearing(), -e.y_bearing());
    c.show_text(s)?;
    c.restore()
}

fn path(c: &Context, points: &[(f64, f64)]) {
    c.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        c.line_to(x, y);
    }
}

fn logo(c: &Context, x: f64, y: f64) -> Result<(), Error> {
    c.save()?;
    c.translate(x, y);
    c.move_to(0., 38.);
    c.curve_to(5., 16., 22., 4., 38., 0.);
    c.curve_to(30., 11., 30., 25., 35., 38.);
    c.line_to(23., 38.);
    c.line_to(21., 18.);
    c.line_to(10., 29.);
    c.line_to(16., 29.);
    c.line_to(11., 38.);
    c.close_path();
    c.fill()?;
    c.select_font_face("Liberation Sans", FontSlant::Italic, FontWeight::Bold);
    // The printed wordmark is heavier than any bold system face; double strike it.
    for dx in [0., 0.8] {
        label(c, "ATTACK SHARK", 37. + dx, 12., 115., 12.)?;
    }
    c.new_path();
    c.set_line_width(1.7);
    for i in 0..=10 {
        c.line_to(37. + 4. * i as f64, 31. + 3. * (i % 2) as f64);
    }
    c.stroke()?;
    c.restore()
}

fn bin(c: &Context, x: f64, y: f64, s: f64) -> Result<(), Error> {
    c.save()?;
    c.translate(x, y);
    c.scale(s, s);
    c.set_line_width(2.3);
    path(c, &[(0., 0.), (59., 59.)]);
    path(c, &[(0., 59.), (59., 0.)]);
    path(
        c,
        &[
            (15., 12.),
            (21., 53.),
            (40., 53.),
            (46., 12.),
            (15., 12.),
            (22., 7.),
            (39., 7.),
            (46., 12.),
        ],
    );
    c.rectangle(25., 5., 10., 4.);
    c.rectangle(26., 19., 12., 3.);
    c.stroke()?;
    c.arc(40., 53., 4., 0., TAU);
    c.stroke()?;
    c.restore()
}

fn regulatory(c: &Context) -> Result<(), Error> {
    c.set_line_width(6.);
    path(c, &[(96., 763.), (96., 724.), (115., 724.)]);
    path(c, &[(96., 742.), (115., 742.)]);
    for r in [12., 20.] {
        c.new_sub_path();
        c.arc(134., 742., r, 0.54, TAU - 0.54);
    }
    c.stroke()?;
    path(
        c,
        &[
            (164., 733.),
            (178., 746.),
            (209., 709.),
            (202., 727.),
            (180., 751.),
        ],
    );
    c.fill()?;
    label(c, "RoHS", 165., 750., 46., 10.)?;
    label(c, "UK", 92., 784., 61., 27.)?;
    label(c, "CA", 92., 816., 61., 27.)?;
    c.set_line_width(7.);
    for x in [108., 145.] {
        c.new_sub_path();
        c.arc(x, 880., 18., 1.45, TAU - 1.45);
    }
    path(c, &[(128., 880.), (143., 880.)]);
    c.stroke()?;
    bin(c, 456., 705., 1.)?;
    bin(c, 526., 773., 0.84)?;
    c.rectangle(529., 833., 43., 11.);
    c.fill()?;
    // Three chasing arrows, each wrapping a rounded corner of a triangle.
    let corner = |k: usize| {
        let a = -PI / 2. + k as f64 * TAU / 3.;
        (551. + 22. * a.cos(), 739. + 22. * a.sin())
    };
    let along = |k: usize, t: f64| {
        let ((x0, y0), (x1, y1)) = (corner(k), corner(k + 1));
        (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
    };
    c.set_line_width(6.);
    for k in 0..3 {
        let (sx, sy) = along(k + 2, 0.9);
        let (cx, cy) = corner(k);
        let (ex, ey) = along(k, 0.1);
        let (lx, ly) = along(k, 0.55);
        c.move_to(sx, sy);
        c.curve_to(cx, cy, cx, cy, ex, ey);
        c.line_to(lx, ly);
        c.stroke()?;
        let ((x0, y0), (x1, y1)) = (corner(k), corner(k + 1));
        let len = (x1 - x0).hypot(y1 - y0);
        let (nx, ny) = ((y0 - y1) / len * 7.5, (x1 - x0) / len * 7.5);
        let (tx, ty) = along(k, 0.8);
        let (bx, by) = along(k, 0.5);
        path(c, &[(tx, ty), (bx + nx, by + ny), (bx - nx, by - ny)]);
        c.close_path();
        c.fill()?;
    }
    c.set_line_width(3.);
    c.arc(545., 880., 24., 0., TAU);
    c.stroke()?;
    c.set_line_width(1.3);
    c.arc(576., 856., 5., 0., TAU);
    c.stroke()?;
    label(c, "R", 574., 853., 4., 6.)?;
    for i in 0..2 {
        c.save()?;
        c.translate(545., 880.);
        c.rotate(i as f64 * PI);
        c.move_to(-20., 9.);
        c.curve_to(-26., -7., -12., -24., 5., -21.);
        c.line_to(1., -15.);
        c.line_to(9., -10.);
        c.curve_to(-3., -8., -16., 1., -20., 9.);
        c.fill()?;
        c.restore()?;
    }
    Ok(())
}

// Atlas coordinates use the 666 by 1280 underside crop. The flank logo
// occupies unused space above the left skate.
pub fn atlas() -> Result<ImageSurface, Error> {
    let image = ImageSurface::create(Format::ARgb32, 1665, 3200)?;
    let c = Context::new(&image)?;
    c.scale(2.5, 2.5);
    c.set_line_join(LineJoin::Round);
    c.select_font_face("Liberation Sans", FontSlant::Normal, FontWeight::Bold);
    c.set_font_size(60.);
    c.set_source_rgba(0., 0., 0., 0.84);
    c.set_line_width(3.5);
    for side in [1., -1.] {
        c.save()?;
        c.translate(333., 0.);
        c.scale(side, 1.);
        c.move_to(247., 326.);
        c.curve_to(247., 304., 202., 302., 193., 320.);
        c.line_to(106., 497.);
        c.curve_to(101., 507., 102., 512., 102., 561.);
        c.curve_to(102., 572., 109., 578., 119., 578.);
        c.line_to(205., 578.);
        c.curve_to(227., 578., 238., 563., 238., 541.);
        c.close_path();
        c.move_to(102., 704.);
        c.curve_to(102., 693., 109., 688., 118., 688.);
        c.line_to(209., 688.);
        c.curve_to(238., 688., 250., 707., 250., 735.);
        c.line_to(256., 907.);
        c.curve_to(257., 922., 250., 926., 239., 926.);
        c.line_to(194., 926.);
        c.curve_to(182., 926., 178., 920., 174., 911.);
        c.line_to(106., 770.);
        c.curve_to(101., 759., 102., 750., 102., 704.);
        c.stroke()?;
        c.restore()?;
    }
    path(
        &c,
        &[
            (253., 284.),
            (413., 284.),
            (450., 335.),
            (391., 475.),
            (275., 475.),
            (216., 335.),
        ],
    );
    c.close_path();
    c.stroke()?;
    path(
        &c,
        &[
            (263., 846.),
            (403., 846.),
            (451., 944.),
            (414., 1000.),
            (252., 1000.),
            (215., 944.),
        ],
    );
    c.close_path();
    c.stroke()?;
    c.rectangle(314., 902., 38., 11.);
    c.rectangle(317., 913., 32., 27.);
    c.fill()?;
    c.set_source_rgb(0.33, 0.33, 0.33);
    for x in [322., 338.] {
        for y in [915., 927.] {
            c.rectangle(x, y, 5., 5.);
        }
    }
    c.fill()?;
    c.set_source_rgb(1., 1., 1.);
    logo(&c, 258., 299.)?;
    logo(&c, 10., 20.)?;
    for (s, x, y, w, h) in [
        ("2.4G", 274., 346., 32., 12.),
        ("OFF", 319., 346., 29., 12.),
        ("BT", 368., 346., 19., 12.),
        ("MODEL: X3", 288., 446., 92., 14.),
        ("IPS: 650", 96., 347., 53., 12.),
        ("ACC: 50G", 96., 373., 59., 12.),
        ("DPI: 26000", 97., 398., 72., 12.),
        ("2.4G/Red", 515., 352., 56., 13.),
        ("X3-5.2/Green", 508., 379., 62., 13.),
        ("X3-5.4/Blue", 495., 410., 72., 13.),
        ("DPI", 151., 500., 29., 13.),
        ("Indicator Light", 111., 519., 110., 16.),
        ("Mode", 484., 497., 41., 13.),
        ("Indicator Light", 455., 516., 103., 16.),
        ("Made in", 471., 788., 52., 12.),
        ("China", 479., 806., 38., 12.),
    ] {
        label(&c, s, x, y, w, h)?;
    }
    regulatory(&c)?;
    Ok(image)
}
