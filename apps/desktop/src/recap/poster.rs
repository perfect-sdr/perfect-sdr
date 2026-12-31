// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::files::{self, Folder};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::Tree,
};
use std::{fmt::Write, sync::Arc};

pub(super) const HEIGHTS: [u32; 3] = [1920, 1350, 1080];

pub(super) struct Picture {
    pub preview: Arc<gpui::RenderImage>,
    pixels: Pixmap,
}

impl Picture {
    pub fn png(&self) -> Result<Vec<u8>, String> {
        self.pixels.encode_png().map_err(|e| e.to_string())
    }
    pub fn save(&self) -> Result<String, String> {
        let folder = files::folder(Folder::Pictures)?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let path = folder.join(format!(
            "Radio-{}.png",
            Utc::now().format("%Y%m%d-%H%M%S-%f")
        ));
        let png = self.png()?;
        let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut file, &png).map_err(|e| e.to_string())?;
        Ok(files::short(&path.to_string_lossy()))
    }
}

fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn world(r: &Report, routes: bool) -> String {
    let mut svg = String::from("<g fill='#004039'>");
    for ring in crate::draw::outline() {
        if ring.len() < 3 {
            continue;
        }
        svg.push_str("<path d='M");
        for (x, y) in ring {
            let _ = write!(svg, "{x},{y} ");
        }
        svg.push_str("Z'/>");
    }
    if routes {
        let point =
            |s: &str| Location::from_grid(s).map(|p| (180. + p.longitude, 90. - p.latitude));
        svg.push_str("<defs><clipPath id='earth'><rect width='360' height='180'/></clipPath></defs><g clip-path='url(#earth)'>");
        let mut origins = BTreeSet::new();
        for (a, b) in r.routes.iter().take(500) {
            if let (Some((x, y)), Some((u, v))) = (point(a), point(b)) {
                // Show the shorter arc across the Pacific on both edges of the map.
                let dx = (u - x + 180.).rem_euclid(360.) - 180.;
                let my = (y.min(v) - dx.abs() * 0.22).max(0.);
                for offset in [-360., 0., 360.] {
                    let start = x + offset;
                    let end = start + dx;
                    if start.min(end) > 360. || start.max(end) < 0. {
                        continue;
                    }
                    let mid = start + dx / 2.;
                    let _ = write!(
                        svg,
                        "<path d='M{start} {y} Q{mid} {my} {end} {v}' fill='none' stroke='#fffdba' stroke-width='1.2'/>"
                    );
                }
                let _ = write!(svg, "<circle cx='{u}' cy='{v}' r='1.8' fill='white'/>");
                origins.insert(a);
            }
        }
        for origin in origins {
            if let Some((x, y)) = point(origin) {
                let _ = write!(
                    svg,
                    "<circle cx='{x}' cy='{y}' r='3' fill='#ff743c' stroke='white' stroke-width='0.8'/>"
                );
            }
        }
        svg.push_str("</g>");
    }
    svg.push_str("</g>");
    svg
}

fn render(body: &str, w: u32, h: u32, aurora: bool) -> Result<Pixmap, String> {
    let pictures = if aurora {
        vec![Some(Arc::new(
            include_bytes!("../../assets/aurora.png").to_vec(),
        ))]
    } else {
        vec![]
    };
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='{w}' height='{h}'>{body}</svg>"
    );
    let tree = Tree::from_str(&svg, &crate::card::options(pictures)).map_err(|e| e.to_string())?;
    let mut p = Pixmap::new(w, h).ok_or("Invalid image size")?;
    resvg::render(&tree, Transform::default(), &mut p.as_mut());
    Ok(p)
}

fn preview(p: &Pixmap) -> Arc<gpui::RenderImage> {
    let image = image::RgbImage::from_fn(p.width(), p.height(), |x, y| {
        let c = p.pixels()[(y * p.width() + x) as usize];
        image::Rgb([c.red(), c.green(), c.blue()])
    });
    crate::sstv::rendered(image)
}

pub(super) fn map(r: &Report) -> Option<Arc<gpui::RenderImage>> {
    let svg = format!(
        "<rect width='100%' height='100%' fill='#c1e8db'/><g transform='scale(2)'>{}</g>",
        world(r, true)
    );
    render(&svg, 720, 360, false).ok().map(|p| preview(&p))
}

pub(super) fn make(r: &Report, o: Options) -> Result<Picture, String> {
    let h = HEIGHTS[o.shape];
    let tall = h == 1920;
    let aurora = o.theme == 0;
    let (ink, accent) = if aurora {
        ("#ffffff", "#72ff9f")
    } else {
        ("#003f38", "#003f38")
    };
    let mut svg = if aurora {
        format!(
            "<image width='1080' height='{h}' preserveAspectRatio='xMidYMax slice' xlink:href='picture:0'/><rect width='1080' height='{h}' fill='#070320' opacity='.25'/>"
        )
    } else {
        let mut bg = format!("<rect width='1080' height='{h}' fill='#fff20c'/>");
        for i in 0..21 {
            let x = 600 + i * 25;
            let _ = write!(
                bg,
                "<path d='M{x} -20 c-75 170 320 60 290 360 s-90 280 220 450' fill='none' stroke='#00584c' stroke-width='2' opacity='.45'/>"
            );
        }
        let scale = match h {
            1920 => 3.,
            1350 => 2.10,
            _ => 1.60,
        };
        let _ = write!(
            bg,
            "<g transform='translate({} {}) scale({scale})'>{}</g>",
            540. - 180. * scale,
            h as f64 - 170. * scale,
            world(r, o.routes)
        );
        bg
    };
    let lang = o.language.unwrap_or(0);
    let tr = |en: &'static str, de: &'static str, tr: &'static str| [en, de, tr][lang];
    let s = &r.stats;
    let period = match r.span {
        Span::All => tr("ALL TIME", "GESAMT", "TÜM ZAMANLAR").to_string(),
        _ => r.span.label(),
    };
    let call = if o.show_call && s.own.len() == 1 {
        s.own[0].0.as_str()
    } else {
        ""
    };
    let title = tr("MY RADIO RECAP", "MEIN FUNKRÜCKBLICK", "RADYO ÖZETİM");
    let sample = if r.sample {
        tr(" • SAMPLE", " • BEISPIEL", " • ÖRNEK")
    } else {
        ""
    };
    let unit = if tall {
        1.0
    } else if h == 1350 {
        0.70
    } else {
        0.55
    };
    let y = |v: i32| (v as f64 * unit) as i32;
    // Keep the visual hierarchy and map margins independent of the export ratio.
    if !aurora {
        if !call.is_empty() {
            let _ = write!(
                svg,
                "<path d='M64 {} h915 l-34 {} H30 Z' fill='{ink}'/>",
                y(348),
                y(130)
            );
        }
        for line in [920, 1078, 1234] {
            let _ = write!(
                svg,
                "<path d='M64 {} H1008' stroke='{ink}' stroke-width='3'/>",
                y(line)
            );
        }
    } else {
        let _ = write!(
            svg,
            "<path d='M62 {} l525 {} -515 {} Z' fill='{accent}'/>",
            y(350),
            y(-15),
            y(32)
        );
    }
    let mut text = |x: i32, y: i32, size: i32, max: i32, color: &str, value: &str| {
        let size = size.min((max as f32 / (value.chars().count().max(1) as f32 * 0.68)) as i32);
        let value = escape(value);
        let _ = write!(
            svg,
            "<text x='{x}' y='{y}' font-family='Saira' font-weight='700' font-size='{size}' fill='{color}'>{value}</text>"
        );
    };
    text(64, y(120), y(54), 930, ink, &format!("PERFECT SDR{sample}"));
    text(64, y(220), y(78), 940, accent, &period);
    text(64, y(326), y(106), 960, ink, title);
    text(
        76,
        y(455),
        y(125),
        860,
        if aurora { accent } else { "#fff20c" },
        call,
    );
    let count = s.contacts.to_string();
    let number = count
        .chars()
        .enumerate()
        .fold(String::new(), |mut v, (i, c)| {
            if i > 0 && (count.len() - i).is_multiple_of(3) {
                v.push(if lang == 0 { ',' } else { '.' });
            }
            v.push(c);
            v
        });
    text(50, y(775), y(365), 950, ink, &number);
    if !aurora {
        text(64, y(892), y(117), 630, accent, "QSO");
    }
    let band = s.bands.iter().max_by_key(|v| v.1);
    let mode = s.modes.first();
    let show = |v: Option<&(String, usize)>| v.map_or("—".to_string(), |v| v.0.clone());
    let km = r.longest.map_or("—".to_string(), |v| format!("{v} km"));
    let values = [
        (
            s.countries.len().to_string(),
            tr("COUNTRIES", "LÄNDER", "ÜLKE"),
        ),
        (
            s.continents.len().to_string(),
            tr("CONTINENTS", "KONTINENTE", "KITA"),
        ),
        (show(band), tr("TOP BAND", "LIEBLINGSBAND", "FAVORİ BANT")),
        (show(mode), tr("TOP MODE", "LIEBLINGSART", "FAVORİ MOD")),
        (
            km,
            tr("LONGEST CONTACT", "WEITESTER KONTAKT", "EN UZAK GÖRÜŞME"),
        ),
    ];
    for (i, (value, label)) in values.iter().enumerate() {
        let x = if i % 2 == 0 { 64 } else { 570 };
        let baseline = if aurora {
            1080 + 245 * (i / 2) as i32
        } else {
            1010 + 156 * (i / 2) as i32
        };
        let max = if i == 4 { 946 } else { 450 };
        text(
            x,
            y(baseline),
            y(if aurora { 116 } else { 100 }),
            max,
            accent,
            value,
        );
        text(x, y(baseline + 54), y(43).max(28), max, ink, label);
    }
    if aurora {
        let _ = write!(
            svg,
            "<g transform='translate(560 {}) rotate(-7) scale(1 {unit})'><path d='M0 0 H432 L400 157 H-32 Z' fill='{accent}'/><text x='45' y='126' font-family='Saira' font-weight='700' font-size='144' fill='#120c2b'>QSO</text></g>",
            y(815)
        );
    }
    let pixels = render(&svg, 1080, h, aurora)?;
    Ok(Picture {
        preview: preview(&pixels),
        pixels,
    })
}
