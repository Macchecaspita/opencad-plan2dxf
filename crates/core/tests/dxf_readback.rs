//! The DXF written is read back by a CAD library: layers, lineweights,
//! colours and hatches arrive as written.

use acadrust::entities::EntityType;
use acadrust::io::dxf::DxfReader;
use acadrust::types::{Color, LineWeight};
use plan2dxf_core::{Drawing, Hatch, Layer, Line, Text};

fn read(s: &str) -> acadrust::CadDocument {
    DxfReader::from_reader(std::io::Cursor::new(s.as_bytes().to_vec())).unwrap().read().unwrap()
}

#[test]
fn a_cad_library_reads_layers_weights_colours_and_hatches() {
    let d = Drawing {
        lines: vec![
            Line { width: 0.466, ..Line::new([0.0, 0.0], [4000.0, 0.0], Layer::Walls) },
            Line { width: 0.169, color: [199, 34, 5], ..Line::new([0.0, 100.0], [4000.0, 100.0], Layer::Hatches) },
        ],
        hatches: vec![Hatch {
            rings: vec![vec![[0.0, 0.0], [4000.0, 0.0], [4000.0, 3000.0], [0.0, 3000.0]], vec![[1000.0, 1000.0], [2000.0, 1000.0], [2000.0, 2000.0], [1000.0, 2000.0]]],
            color: [254, 232, 165],
            layer: Layer::Hatches,
        }],
        texts: vec![Text { at: [10.0, 20.0], height: 250.0, angle: 0.0, value: "Soggiorno".into(), layer: Layer::Texts }],
        ..Drawing::default()
    };
    let doc = read(&plan2dxf_core::dxf::write(&d));
    for l in Layer::ALL {
        assert!(doc.layers.get(l.name()).is_some(), "manca il layer {}", l.name());
    }
    let ents: Vec<&EntityType> = doc.entities().collect();
    assert_eq!(ents.len(), 4, "{ents:?}");
    let lines: Vec<_> = ents.iter().filter_map(|e| if let EntityType::Line(l) = e { Some(l) } else { None }).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].common.layer, "MURI");
    assert_eq!(lines[0].common.line_weight, LineWeight::Value(50));
    assert_eq!(lines[0].common.color, Color::from_index(7));
    assert_eq!(lines[1].common.line_weight, LineWeight::Value(18));
    assert_eq!(lines[1].common.color.rgb(), Some((199, 34, 5)));
    assert!((lines[0].end.x - 4000.0).abs() < 1e-9);
    let hatch = ents.iter().find_map(|e| if let EntityType::Hatch(h) = e { Some(h) } else { None }).expect("retino");
    assert_eq!(hatch.common.layer, "RETINI");
    assert!(hatch.is_solid);
    assert_eq!(hatch.paths.len(), 2);
    assert_eq!(hatch.common.color.rgb(), Some((254, 232, 165)));
    let area = hatch.area().unwrap();
    assert!((area - 11_000_000.0).abs() < 1.0, "{area}");
    assert!(ents.iter().any(|e| matches!(e, EntityType::Text(t) if t.value == "Soggiorno")));
}
